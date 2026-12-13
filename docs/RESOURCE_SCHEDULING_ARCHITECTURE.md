# Resource scheduling architecture

## Ownership

- `hanacreate-device` (platform adapters, to be extracted) observes CPU topology, GPU adapter limits, process/system memory, paging, storage and thermal signals.
- `hanacreate-renderer::resource_model` defines platform-neutral snapshots, workload costs, pressure classification and admission primitives.
- `RendererResourceManager` owns renderer cache residency. Its pools contain disposable decoded/rendered data only.
- `TileScheduler` owns queued tile work and priority. It does not own device allocations.
- `hanacreate-session` and `hanacreate-document` own accepted edits and authoritative document revisions. They must not await renderer admission.

No global mutex should span platform sampling, document transactions, GPU submission or cache eviction. Platform adapters publish immutable `DeviceSnapshot` values; subsystem owners account their own live allocations and periodically consume new allowances.

## Resource dimensions

`DeviceSnapshot` deliberately distinguishes CPU execution, GPU execution/queue depth, system/process memory, paging activity and storage latency/throughput. GPU shared-memory status is explicit. Missing telemetry is `None`, not zero and not unlimited.

`ResourceCost` is a vector, not a scalar: CPU, GPU, transient memory bytes, memory bandwidth and storage I/O. This prevents a cheap CPU operation from appearing equivalent to a GPU-heavy wet brush simply because both are one queued item. Costs must be calibrated from measured workloads; example values must never be treated as device facts.

## Admission invariants

1. `InteractiveInput` is always admitted to the authoritative transaction path.
2. Renderer/cache admission may fail; the fallback is recomputation or render-on-demand, never loss of document data.
3. Active and visible work outrank speculative prefetch, thumbnails and history previews.
4. Critical pressure defers speculative/background work before visible output.
5. Quality/density is part of the tile demand key. Resource pressure changes scheduling urgency and residency, not requested resolution.
6. Export dimensions are explicit output requirements. Export uses bounded streaming, not lower-resolution fallback.
7. Battery percentage, charging state and battery-saver mode are not scheduler inputs and must never reduce rendering performance or fidelity.
8. Thermal throttling is a measured hardware/OS condition, not a battery policy. It may defer speculative work to protect interactive deadlines, but must not lower brush quality, tile density or export dimensions.

## Feedback and calibration

The first implementation adds a platform-neutral telemetry contract, a Linux `/proc` sampler for CPU utilization, process RSS, available RAM, swap paging rates and major faults, and measured-cost feedback primitives. It does not yet collect every signal on every platform. Adapters must report only values they can actually measure. Linux swap rates remain in kernel page units until the platform adapter supplies page size; they are not mislabeled as bytes. Cost profiles should be keyed by adapter/backend/driver/OS/renderer version and invalidated when those inputs change.

The benchmark harness should measure CPU brush evaluation, tile decode, GPU allocation, texture sampling, compute throughput, compositing, upload/readback, pipeline creation, and end-to-end stylus-to-visible-pixel latency. Record p50/p95/p99, allocation failures and thermal state over sustained runs. Calibration is background-priority and must stop during active painting. Per-brush fingerprints include procedural program identity/version, canonical parameter hash, tile density, pixel format, backend identity and pipeline version. Allocation diagnostics distinguish observed allocation failure from suspected fragmentation; a large allocation failing despite nominal headroom is a signal to investigate, not proof of fragmentation.

## Deliberate non-goals

- Do not classify any adapter as weak from its model name or software/hardware category. Runtime workload measurements drive performance policy. Existing model-specific driver workarounds are retained only where they address reproduced correctness or driver-crash failures (Mali Vulkan texture corruption; old PowerVR Rogue Vulkan submission crashes), never to reduce performance tier or image quality.
- Do not use battery level, charging state or power-saver mode as a performance-tier signal. There is intentionally no battery telemetry in the scheduler contract.
- Do not silently lower rendering quality under thermal or memory pressure; defer optional work and preserve requested fidelity.
- Do not treat integrated-GPU memory as dedicated VRAM. Shared-memory contention is represented explicitly.
- Do not use swap capacity as usable RAM. Paging rates and major faults indicate pressure even when nominal available memory appears adequate.
- Do not let one coordinator mutex become a new bottleneck. Allowances are immutable snapshots; allocation ownership stays local.
- Do not move hot per-stamp/per-pixel accounting into a central synchronized path. Aggregate counters per worker/queue and publish periodically.

## Remaining integration work

- Android: combine ActivityManager memory, `/proc/meminfo`, process stats, Android thermal APIs and GPU adapter/device limits; expose only available signals.
- iOS: combine process memory headroom, Metal recommended working set, thermal state and GPU command-buffer timing; do not label recommended working set as free VRAM.
- Linux/desktop: the renderer module now samples `/proc/meminfo`, `/proc/vmstat`, `/proc/self/status` and `/proc/stat`; wire its snapshots into the native session resource policy and add backend-specific GPU timing.
- Windows/macOS: add native process/system memory, thermal and GPU telemetry adapters.
- Connect actual resource allocations to the ledger and measured execution feedback to tile/stamp chunk sizing.
- Replace fixed concurrency caps only after per-device sustained benchmarks demonstrate safe worker counts.

## Evidence status

The platform-neutral type/admission layer, Linux sampler, reservation-lease primitive, telemetry provenance types, priority aging, per-brush workload identity, allocation-fragmentation diagnostics and latency attribution are source changes. The legacy GPU weak-tier API and software-renderer quality downgrade have been removed. End-to-end platform telemetry, live allocation attribution, benchmark-driven GPU chunk sizing and cross-platform sustained benchmarks are not yet integrated and must not be described as complete.
