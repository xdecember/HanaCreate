# HanaCreate resource policy

## Ownership

The document model owns the logical layer graph. It does not own CPU/GPU residency and does not
reject layers because of a memory estimate. The renderer owns decoded tile caches and GPU working
sets. Storage owns bounded object reads and streaming. Platform adapters report current memory
samples; they do not calculate document layer capacity.

## Runtime policy

`hanacreate-renderer::MemoryPressureManager` classifies available system memory with hysteresis:

| State | Enter/recover threshold | Renderer budget multiplier | Background jobs |
|---|---:|---:|---:|
| Normal | above 15% entry / 22% recovery | 100% | 2 |
| Moderate | at or below 15%; recover above 22% | 75% | 1 |
| Critical | at or below 6%; recover above 10% | 50% | 0 |

`RendererResourceManager` owns independent pools for CPU-decoded tiles, GPU-resident tiles, and GPU
working textures. `update_memory` resizes all three transactionally and returns the evicted keys
for each pool, so the renderer can release the actual decoded buffers and GPU allocations.
`ResidencyPool` removes background and prefetch entries before visible entries. Active edits are
protected; if those entries alone exceed a requested capacity, the update fails without partially
changing any pool or the pressure state. `RendererResourceManager::pop_next_tile_work` applies the
pressure state's background-job allowance at dispatch time: normal permits two background jobs,
moderate one, and critical suspends background work while visible and active-edit work remains
eligible. A cache miss is a render-on-demand decision, not a document edit failure.

Budgets are a conservative bootstrap based on total and available system RAM and an optional GPU
cap. Android, iOS, and desktop feed their platform samples through the same Rust
`update_device_memory_sample` entry point. Android refreshes on `onTrimMemory`, iOS refreshes on
backgrounding and memory warnings, and desktop polls every five seconds while its event loop is
awake (including while the gallery is showing). The compatibility renderer maps the CPU budget to
its legacy raster working set and combines the two GPU shares into its single legacy residency
budget. The native session's decoded-tile cache now reserves actual RGBA16 byte buffers in the CPU
pool and removes those buffers when their keys are evicted. `GpuTileBufferCache` owns actual wgpu
buffers and drops their handles on GPU-pool eviction; the desktop native-tile preview uses this
cache, and a runtime GPU test verifies allocation and release under pressure. The legacy
compatibility canvas still stores full-layer textures, but its policy no longer subtracts a fixed
seven full-canvas buffers from the layer budget; the system's available-memory sample already
reflects allocations held by the existing canvas and process. The main ProCraft compatibility
canvas has not yet migrated its complete layer texture set to the new tile cache, and platform GPU
telemetry remains a budget estimate rather than driver-reported live allocation accounting.

## Boundaries retained

HanaVeronica's format work demonstrates the right boundary for hard limits: cap an individual
allocation/decompression operation, validate structural depth and lengths, and stream/chunk large
payloads. HanaCreate follows that pattern: a maximum group nesting depth is a structural safety
limit, while top-level layer count is not a document capacity limit. Group nesting is bounded at 128
levels to protect recursive validation and traversal. Cache misses and memory pressure affect render
scheduling, not document validity.

The AZenith control code uses hysteresis to avoid control oscillation. HanaCreate applies that
pattern to memory-pressure transitions, with distinct entry and recovery thresholds.

## Benchmark

Run the deterministic policy benchmark with:

```sh
cargo run --release -p hanacreate-renderer --example resource_policy_bench
```

It replays 20,000 admissions in each of the three independent pools while transitioning the same
live pools from normal to moderate to critical pressure. It reports per-pool budgets, cache
admissions, render-on-demand fallbacks, evictions, and elapsed policy time. The policy benchmark measures admission throughput. The matched GPU benchmark allocates and
initializes 128 real 256 × 256 RGBA16 wgpu buffers, renders a procedural stamp through the compute
kernel, waits for GPU completion on every measured frame, applies critical pressure, and measures
the retained active-edit tile again. It reports p50/p95/p99/max frame completion latency and actual
cache-owned buffer counts/bytes. The runner records the source diff fingerprint, revision, binary
SHA-256, device details, per-trial system load/memory samples, raw output, and trial metrics. Each
trial is committed to a SQLite evidence database as it completes; JSON is the portable summary.
This follows HanaVeronica's matched-trial provenance approach. Run repeated trials with the same
release binary:

```sh
python3 tools/verify/benchmark_gpu_tiles.py --trials 5
```

The native-session decoded-tile regression and renderer GPU-cache integration test remain focused
allocation/eviction checks. The GPU benchmark is a tile-kernel microbenchmark, not yet a complete
interactive-canvas compositor benchmark.

### RMX1971 ARM64 benchmark result

Debug build, 20,000 requests per pressure state, 256 × 256 tiles (4 bytes per CPU pixel and 8
bytes per GPU pixel). The old full-canvas accounting estimate is 113 layers for a 6103 × 1500
canvas on an 8 GiB device. The new policy keeps three separate pools and shrinks the same live
pools across pressure transitions:

| Pressure | CPU budget / cached | GPU resident budget / cached | GPU working budget / cached |
|---|---:|---:|---:|
| Normal | 1,024 MiB / 12,314 | 768 MiB / 8,318 | 256 MiB / 6,320 |
| Moderate | 128 MiB / 6,020 | 192 MiB / 6,020 | 64 MiB / 6,020 |
| Critical | 33 MiB / 6,020 | 50 MiB / 6,020 | 17 MiB / 6,020 |

Each pool used render-on-demand for requests it could not retain. The benchmark verified that used
bytes stayed within each pool's budget and that pressure transitions evicted lower-priority cache
entries. Pressure transitions additionally evicted 3,585 / 378 CPU entries, 1,152 / 284 GPU-resident
entries, and 385 / 94 GPU-working entries (moderate / critical). The latest debug run took 13.3 s,
4.1 s, and 2.3 s for the three 20,000-request rounds; resizing itself took 14.8 ms and 2.5 ms.
Timings are host-specific policy costs, not GPU frame times or end-user performance claims.

### Allocation integration checks

- `cargo test -p hanacreate-session --lib decoded_tile_cache_owns_real_bytes_and_releases_them_on_pressure_eviction`
  renders and retains 500 real 64 × 64 RGBA16 tiles (15.6 MiB), then confirms a pressure update
  removes cached byte buffers and that an evicted tile renders correctly on demand.
- `cargo test -p hanacreate-renderer --test gpu_present gpu_tile_cache_releases_real_buffer_handles_when_pressure_evicts_them`
  allocates a 12 MiB wgpu storage buffer, then confirms a critical-pressure resize evicts its key,
  drops the cache-owned buffer handle, and reports zero retained GPU working-set bytes. The observed
  adapter was Turnip Adreno 616 on Vulkan.
- The desktop `HANACREATE_NATIVE_TILE_PREVIEW` path now allocates its GPU tile through this cache;
  it is a real allocation integration point, not yet the production document compositor.

## Import behavior

- PSD keeps the layer graph and lazy pixel references; the former whole-file `TooManyLayers` rejection
  is gone. Canvas edge validation remains.
- CLIP decodes and writes one raster layer at a time. A layer that exceeds the current single-layer
  decode budget is marked unsupported rather than rejecting the document; the original `.clip`
  source is copied to the artwork with a bounded file copy so the omitted raster payload remains
  recoverable.
- PDF renders pages to individual PNG files, validates one page at a time, and copies those files
  into the artwork one at a time. The page-count-vs-layer-budget rejection is gone. The render target
  defaults to 300 DPI and uses the supported canvas edge as its upper dimension boundary.

### Import stress results (RMX1971 ARM64)

- The 113-layer PSD integration test passed. Its 116 MiB PSD contained 113 layers at 6103 × 1500
  (about 35 MiB decoded per layer). Import completed in 565.1 s with a measured peak of 140 MiB,
  approximately four decoded layers; retaining all decoded layers simultaneously would require
  about 7.9 GiB. This validates bounded, incremental import rather than a layer-count rejection.
- The PDF streaming regression passed with more pages than the former layer-cap threshold. Each
  page remains file-backed and is saved as a layer without retaining all page pixels in memory.
- The Zig preload policy passed all five tests natively on AArch64 with `zig test -mcpu baseline
  crates/core/zig/preload_policy.zig`. The default native CPU target raised SIGILL on this kernel;
  baseline code generation executes correctly.

### Matched cache benchmarks (RMX1971 / Turnip Adreno 616)

Run both reproducible benchmark harnesses; they share a SQLite evidence database and retain
revision/diff fingerprints, binary hashes, raw trials, memory samples, CPU busy percentage, thermal
zones, and CPU governor:

```sh
python3 tools/verify/benchmark_session_tiles.py
python3 tools/verify/benchmark_gpu_tiles.py --trials 3
```

Latest matched release measurements on this device:

- CPU decoded-tile cache: 256 × 256 RGBA16F tiles (128 MiB). Median cold fill 313.2 ms; median
  warm lookup 0.340 ms for the full 256-tile pass (920× faster). At critical pressure it evicted
  209 entries and retained 47 entries (23.5 MiB), including the active-edit tile.
- GPU working-set cache: 128 real 256 × 256 RGBA16F `wgpu` buffers (64 MiB). Median allocation
  60.9 ms; critical-pressure update 0.749 ms; 105 buffers evicted and 23 retained (11.5 MiB).
  Across 600 GPU-completion-synchronized frames per state, median p50/p95/p99 were 1.003/3.428/
  5.560 ms at normal pressure and 1.022/2.783/4.783 ms at critical pressure.
- These are tile-cache/kernel benchmarks, not a complete app-canvas compositor benchmark. CPU
  busy samples during the GPU trials ranged from 48.8% to 91.1%, with CPU-zone temperatures up to
  64.9 °C; treat frame timings as loaded-device measurements, not an idle-device baseline.

### Platform build verification

The Android Kotlin source compiles successfully with the existing generated UniFFI bindings when
native build and binding-generation tasks are skipped. A full `cargoBuildDebug` is currently blocked
on the ARM64 development host: `cargo-ndk` is not installed, and the installed Android NDK only has
`linux-x86_64` host tools. Desktop `procraft-core` and desktop application checks pass. The iOS
Swift target still requires a macOS/Xcode build host.
