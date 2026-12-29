# OOM and Process-Kill Resilience Brainstorm

Investigation note, not a code change. It combines targeted static evidence from Clip Studio Paint
(CSP) 5.1.4 Android with an audit of HanaCreate's current memory paths. Labels used below:
**Observed** (directly in ELF disassembly, strings, manifest, or source), **Inferred** (consistent
with several observations but not proven), **Unknown** (not established).

## 0. Bottom line

1. **Android can always kill the process.** No app-side change prevents LMK/low-memory kills
   outright. The practical goals are to reduce peak and resident memory, shed earlier and more
   completely, fail allocations gracefully where possible, and recover cleanly after death.
2. **CSP's native runtime has a real two-level trim handler, dual `/proc` + `ActivityManager`
   telemetry, and a compressed disk-backed swap subsystem.** The trim path is statically mapped;
   the swap subsystem's exact policy is still unresolved.
3. **HanaCreate already has the right skeleton** (trim callback, pressure manager, budgets,
   journal/SQLite autosave, exit-reason logging), but several wires do not reach the live canvas:
   an already-open legacy canvas keeps the `resident_budget` captured at open, and trim does not
   park/release its resident layer textures.
4. **The biggest peaks are at open/import/save**, where full-canvas layers, compressed copies,
   upload buffers, whole-file reads, and `wgpu::Device::create_buffer`/texture creation happen
   without hard admission accounting or process-level headroom checks.
5. **Highest-return changes:** complete the trim ladder with live budget propagation and immediate
   GPU shedding; cap peak allocations during open/import/export; track and cap renderer-owned
   bytes; make GPU allocation failures recoverable; add post-low-memory adaptive startup and a
   bounded disk-backed spill for cold layers.

## 1. What "not crash / not be killed" can and cannot mean

- **Rust allocation failure normally aborts.** `Vec`/`Box`/`String` growth calls the global
  allocator and aborts on failure; it is not a recoverable `Result`. A custom allocator is
  constrained by the workspace `unsafe_code = "deny"` lint. `try_reserve` on large `Vec`s is safe
  and can turn specific large allocations into errors, but it cannot protect every allocation.
- **Android low-memory kills are external.** `REASON_LOW_MEMORY`,
  `REASON_EXCESSIVE_RESOURCE_USAGE`, and LMK `SIGKILL` do not run app cleanup. The app can only
  reduce the odds by keeping RSS/PSS low and by making durable state small and early.
- **A GPU allocation can fail without a Rust panic.** `wgpu` buffer/texture creation is not a
  `Result`; driver OOM can surface as a wgpu error, a lost device, or a process abort on some
  backends. This needs explicit error scopes, device-loss handling, and budgets that leave
  headroom.
- **`largeHeap="true"` does not protect native memory.** It raises the Java heap ceiling, not
  native/GPU headroom; HanaCreate's heavy allocations are largely native and GPU. CSP does not
  declare `android:largeHeap` (**Observed** in both manifests).

## 2. CSP 5.1.4 observed evidence

Target: `Databases/base.apk`, native library extracted to
`extracts/csp-native-lib.so` (195,388,760 bytes, SHA-256
`9c0bd89ee87f7a0540a5f9b99f543789b3e82dbe664e553144b635a6364b32d5`, ELF64 AArch64, `.text` VA
`0x3f93660` size `0x782b9d4`, no `.symtab`). AArch64 `.text` file offset = VA − `0x4000`;
`.rodata` VA equals file offset. Evidence is static disassembly and string/RTTI inspection;
no device profiling was performed.

### 2.1 Native trim callback path

- `Java_..._onNdkTrimMemory` at `0x7abf868` loads a callback pointer from BSS `0xbc10c28` and
  tail-jumps to the registered handler `0xac02cd4` (**Observed**).
- The pointer is installed/cleared at `0xac01dbc`–`0xac01dcc` inside function `0xac01cf4`
  (**Observed**).
- Handler `0xac02cd4` starts with level 1 and selects level 2 when Android's trim level exceeds
  `0x4f` (80 = `TRIM_MEMORY_COMPLETE`). It reads an initial Java int (`w21`), queries cached
  ActivityManager state, updates the native pressure manager at `0xac022d0` under mutex
  `0xbcb60ec0`, and copies/creates callback tasks with `_Znwm` (**Observed**).
- Threshold logic observed around `0x190` (**Observed**):
  - `w21 < 400` → level 1.
  - If `w21 >= 400`: level 2 when trim level > 79, **or** `MemAvailable < 300,000,001` bytes
    (~286 MiB), **or** global used% > 84; otherwise level 1.
  - `MemAvailable > 999,999,999` bytes (~954 MiB) forces level 1.
  - The source/meaning of `w21` is **Unknown**; it may be a memory or process-state value, so
    these numbers are inspiration, not a spec to copy blindly.
- JNI helper classes/methods resolved from metadata (**Observed**):
  `com/celsys/pwlegacyandroidhelpers/PWLegacyJniActivityManagerAndroid` with
  `getActivityManagerFromContext`, `newAndGetMemoryInfo`, `newAndGetMemoryInfoViaActivityManager`,
  `getMemoryInfo`, `newAndGetMyMemoryState`, `getMyMemoryState`; `RunningAppProcessInfo` getters
  `getImportance`, `getLastTrimLevel`; `ApplicationExitInfo` helper
  `...PWLegacyJniApplicationExitInfoAndroid` and `getReason`.

### 2.2 Memory sampler

- Function `0xa29eda0` parses `/proc/meminfo` (`MemTotal:`, `MemAvailable:`) and a second
  `/proc/` source with `VmSize:`, `VmRSS:`, `VmSwap:` (exact path unresolved; likely
  `/proc/self/status`). If `/proc` parsing fails it falls back to JNI `ActivityManager.MemoryInfo`
  (**Observed**).
- Sampler output struct fields (**Observed**):
  - `+0x00` `MemTotal` bytes
  - `+0x08` `MemAvailable` bytes
  - `+0x10` `VmSize` bytes
  - `+0x18` `VmSize − (resident+swap)` bytes
  - `+0x20` `VmRSS + VmSwap` bytes
  - `+0x28` global used% = `((total − available) / total) * 100`
  - `+0x2c` `(VmRSS + VmSwap)` MiB
  - Fallback fills equivalent total/available/used fields from Java and computes used%.

**Inferred:** CSP drives pressure decisions from both system-wide availability and its own process
footprint, not just a single percentage. That is directly applicable to HanaCreate.

### 2.3 Swap subsystem

Observed RTTI type names (**Observed**):

- `PWSwapVirtualMemoryPool`
- `PWSwapAllocator`, `PWSwapCompressedMemoryAllocator`, `PWSwapCompressedMemoryAllocator::ThreadResource`
- `PWSwapCompressedMemoryBlock`, `PWSwapMemoryBlock`, `PWSwapMemoryBlockCollectorContainer`
- `PWSwapCompressor`
- `PWSwapFile`, `PWSwapFileSegment`, `PWSwapMemoryMappedFileHandle`

Observed imports (**Observed**): `mmap`, `madvise`, `munmap`, `ftruncate`, `open`, `pread`,
`fsync`, `statvfs`, and zlib `inflate`/`deflate`. The `PWSwapVirtualMemoryPool` constructor at
`0xaedc70c` allocates a `0x88`-byte object and stores vtable address point `0xb9dfcf8`
(**Observed**).

**Inferred:** CSP keeps large/cold buffers in a compressed, file-backed virtual-memory pool with
explicit dirty writeback and free-space checks. The exact eviction policy, block sizes,
compression algorithm choice, quotas, thread-safety, and lifecycle are **Unknown**; earlier
xref attempts for `SwapfileVolume` were confounded by vectorized string-copy routines.

### 2.4 Strings and manifest

- Resource/preference strings exist in the APK: `memory_resource_limit_exit_count`,
  `VramLimitPercent`, `VramLimitPercentForDisplayForiOS`, `SwapfileVolume`,
  `Memory limit exceeded` (**Observed presence; use sites unresolved**). The first name suggests a
  persisted count of runs ended by a memory limit, and the others memory/GPU/swap settings, but
  their actual behavior is **Unknown**.
- CSP's manifest dump does not declare `android:largeHeap` (**Observed**).

### 2.5 CSP mechanism summary

| CSP mechanism | Evidence level | HanaCreate analogue |
|---|---|---|
| JNI trim callback → native handler | Observed path; level thresholds observed | `MainActivity.onTrimMemory` exists but is coarse |
| Two-level pressure decision using trim level, `MemAvailable`, used%, process state | Observed thresholds; `w21` unknown | One `MemoryPressureManager` with 15%/6% thresholds |
| `/proc` self + system memory + `ActivityManager` fallback | Observed | Only `ActivityManager.MemoryInfo.totalMem/availMem` on trim/open |
| Track last run exit reason | Observed JNI helper classes | `AppLog.lastRuns` already logs `ApplicationExitInfo` |
| Compressed mmap/file swap pool | RTTI + imports + constructor observed; policy unknown | No disk-backed spill; in-RAM LZ4 parking only |
| No `largeHeap` declaration | Observed | `largeHeap="true"` in HanaCreate manifest |
| `memory_resource_limit_exit_count` | String observed; logic unknown | Exit reasons logged but not persisted as adaptive counters |

## 3. HanaCreate current state and concrete gaps

### 3.1 Already in place

- `AndroidManifest.xml`: `android:largeHeap="true"` (**Observed**).
- `MainActivity.onTrimMemory`: reads `ActivityManager.MemoryInfo`; if both values are non-zero
  calls `vm.updateMemoryPolicy(total, avail)`; for `level >= TRIM_MEMORY_RUNNING_LOW` calls
  `vm.session?.trimMemory()`, `vm.trimHanaMemory()`, and `vm.letGoOfPreviews()` (**Observed**).
- `CanvasViewModel` feeds an initial memory sample at startup and on native session open; exposes
  `updateMemoryPolicy`, `trimHanaMemory` (cancels `StartupPreloader` + native tile trim)
  (**Observed**).
- Rust pressure policy: `MemoryPressureManager` with Normal/Moderate/Critical (entry at 15%/6%,
  recovery at 22%/10%), budgets scaled 100%/75%/50%, background tile work limits 2/1/0; three
  independent pools (CPU-decoded tiles, GPU-resident tiles, GPU-working tiles) in
  `hanacreate-renderer` (**Observed**).
- `HanaCreateSession::update_memory` resizes the native tile manager, evicts CPU-decoded tiles,
  and caps object-provider cache at `available/16`; `trim_memory` clears decoded tiles
  (**Observed**).
- Legacy canvas can park layers as LZ4-compressed copies in RAM (`applz4`, `ReadyToPark`, parked
  textures absent) and has `set_resident_budget` (**Observed**).
- Native session uses SQLite with `synchronous=FULL`, WAL, revision/ownership objects, journal
  replay, and durability progress; legacy canvas has `startAutosave` and save-on-`onStop`
  (**Observed**).
- `AppLog` logs historical exit reasons including `REASON_LOW_MEMORY`, `REASON_CRASH_NATIVE`,
  `REASON_ANR`, `REASON_EXIT_SELF`, PSS/RSS at exit, and `CanvasViewModel` guards reopening an
  artwork whose opening previously ended the app (**Observed**).

### 3.2 Gaps and risks found

1. **Live pressure does not resize an already-open legacy canvas.**
   `update_device_memory_sample` stores new atomic budgets, but `Canvas::set_resident_budget` is
   only called when a canvas is created/opened (`core/src/lib.rs` open path, `crop.rs`,
   `scene3d.rs`). An open canvas keeps the `resident_budget` captured at open, so later Moderate/
   Critical samples never reduce its resident layer count. `updateMemoryPolicy` does not touch
   the legacy canvas beyond trim.
2. **`onTrimMemory` does not actually drop resident layer textures or parked copies.**
   `CanvasSession::trim_memory` calls `let_go_of_spares`, clears preview, releases GPU kept
   buffers, and clears `big_pictures`; it does not park non-active layers or reduce
   `Canvas::resident_budget`. Native `HanaSession.trimMemory` clears decoded tiles only. So a
   trim callback does not free the major legacy full-layer GPU textures.
3. **Budget zero means "unlimited".** `Canvas::most_resident()` returns `usize::MAX` when
   `resident_budget == 0`, and `GPU_RESIDENT_BUDGET` starts at `0`. The startup sample normally
   sets it, but a failed/zero/non-positive sample leaves the legacy canvas with no layer cap.
   `updateMemoryPolicy` also returns early on invalid values without establishing a conservative
   fallback.
4. **Trim level severity is collapsed.** `level >= TRIM_MEMORY_RUNNING_LOW` treats
   `TRIM_MEMORY_RUNNING_LOW` (10), `RUNNING_CRITICAL` (15), `UI_HIDDEN` (20), and `COMPLETE` (80)
   as the same action; `TRIM_MEMORY_COMPLETE` does not trigger a stronger response. There is no
   `onLowMemory` override and no `lowMemory`/`threshold` input to the policy.
5. **Telemetry is callback-only.** Android only feeds memory on `onTrimMemory` and session open;
   there is no periodic foreground sample, no `Debug.MemoryInfo`/PSS/Java-heap input, no
   `RunningAppProcessInfo.lastTrimLevel`, and no GPU memory feed (`gpu_memory_cap_bytes` is always
   `null`).
6. **Open/import peak allocations are high.**
   - Canvas open decodes up to 6 full-canvas RGBA layers concurrently (`layers_at_once` bounded
     by `budget/8/per`); each decode may build a `ReadyToPark` compressed copy while the full
     RGBA buffer is still live, then uploads through spare GPU buffers. Peak = concurrent RGBA
     layers + compressed copies + upload buffers + GPU textures.
   - Import reads whole files into Kotlin `ByteArray` via `readBytes()` (e.g.
     `CanvasViewModel.kt` lines 1030 and 1050) with no byte cap, before native parsing/sampling.
7. **GPU allocation is budgeted but not fallible.** `GpuTileBufferCache::create_buffer` checks
   wgpu limits, reserves a pool entry, evicts, then calls `wgpu::Device::create_buffer` (not a
   `Result`). Texture creation and other ad-hoc buffers in `gpu/src/canvas.rs` similarly rely on
   wgpu/driver failure behavior. There is no unified accounting of texture vs buffer bytes in the
   legacy canvas (only layer-count-derived `most_resident`) and no explicit lost-device
   recreation path.
8. **No disk-backed spill.** Parked layers stay in RAM as compressed `Vec`s; CSP-style
   file-backed compressed spill does not exist. Under Critical pressure, RAM parked copies still
   count against process RSS.
9. **Post-kill adaptation is informational only.** The app logs `REASON_LOW_MEMORY` and
   `openingEndedApp` asks the user, but there is no persisted low-memory exit counter, no
   automatic conservative budget/preload/residency on the next run, and `endedShortOfMemory`
   only changes dialog wording.
10. **Lifecycle timing risk.** `onStop` triggers `saveNow()` on `Dispatchers.IO` for native and
    legacy state. While backgrounded the process can be killed mid-save, and save/export work can
    itself add memory spikes (snapshots, compression, SQLite checkpointing/VACUUMing). Long
    exports have no foreground protection against background kill.
11. **Unbounded native retry loop.** `HanaSession.beginStroke` loops
    `while (!session.beginStroke(...)) { session.processPendingInput(64u) }` with no retry bound
    or backoff. If the native side rejects persistently (resource/storage failure), this can spin
    on the calling thread instead of surfacing an error.
12. **FFI/panic/allocator limits.** Workspace Clippy lints deny `unwrap`, `expect`, `panic`, and
    indexing outside tests, and root release uses default unwind (not `panic = "abort"`; profile
    `panic = "abort"` entries in member plugin crates are ignored by Cargo in a workspace). That
    reduces one crash class but does not make Rust allocation failures catchable, nor does it
    audit all macro/`assert!`/dependency panics; a raw grep finds thousands of `unwrap`/`expect`
    occurrences including tests, not yet separated from production.

## 4. Prioritized brainstorm

### P0 — Do first: wire pressure to real memory, stop the biggest peaks

#### P0-1. Complete the trim and pressure state machine

**Change**

- Map Android trim levels explicitly instead of one `>=` branch:
  - `RUNNING_MODERATE` (5): cancel speculative preload, trim thumbnails/previews.
  - `RUNNING_LOW` (10): above plus clear decoded tiles, spare GPU buffers, `big_pictures`.
  - `RUNNING_CRITICAL` (15) / `onLowMemory()`: above plus park all non-active layers, drop
    non-visible GRAM/CPU caches, reduce resident budget to a low floor, pause background work.
  - `UI_HIDDEN` (20) / `BACKGROUND` (40): after durable save, release GPU canvas/caches and
    preview bitmaps; keep the document persisted, not resident.
  - `COMPLETE` (80): strongest shed — release all evictable GPU/CPU buffers, drop compressed RAM
    parking (reload from storage/on-demand), keep only the durable document/journal.
- Override `onLowMemory` and feed `MemoryInfo.lowMemory`, `MemoryInfo.threshold`,
  `RunningAppProcessInfo.lastTrimLevel`, and `Debug.MemoryInfo`/`Runtime` heap numbers into the
  pressure policy.
- Add a lightweight foreground sampler (e.g. every 2–5 s on a background thread reading
  `/proc/meminfo` or `ActivityManager.MemoryInfo`, plus a cheap PSS lookup occasionally) so
  pressure is noticed before the next system trim callback.
- Incorporate CSP's absolute-floor idea: add an absolute available-memory floor alongside the
  15%/6% percentages (CSP's observed level-2 trigger includes `MemAvailable < ~300 MB` and
  used% > 84). Tune floor values per device class; do not copy `w21` semantics.

**Acceptance:** each trim level has a distinct measurable drop in owned GPU/CPU bytes and
resident layer count; a foreground allocation burst triggers Moderate/Critical before Android
sends `COMPLETE`; no zero/unknown sample ever means "unlimited".

#### P0-2. Propagate live budgets to already-open canvases and actually park/drop layers

**Change**

- Route `update_device_memory_sample` through the open `Canvas` state: call
  `Canvas::set_resident_budget(new_budget)` and immediately drop/park layers above the new limit
  rather than waiting for a future render.
- On trim, explicitly release non-active-layer GPU textures (keep parked compressed copies only
  if useful and within the new budget), and expose a method returning bytes freed for telemetry.
- Make "0" mean "use the conservative fallback", not unlimited. Set a non-zero default
  `GPU_RESIDENT_BUDGET` derived from device class and override it with the first valid sample.
- Apply the same live-budget contract to native sessions (CPU tile pool, object provider cache)
  and any open auxiliary sessions (crop, 3D model, plugin/pad canvas).

**Acceptance:** unit/integration test opens a multi-layer canvas at a high budget, lowers the
sample to Critical, and observes resident layer textures evicted without a stroke; `resident_budget
== 0` never appears on a live canvas after initialization.

#### P0-3. Cut peak allocations on open, import, and save/export

**Change**

- Open path: lower concurrent full-layer decode (e.g. 1–2 layers under pressure or when layers
  exceed budget), and avoid holding full RGBA + compressed copy + upload buffer simultaneously
  where possible (upload then compress from the uploaded texture readback, or compress from the
  source payload streaming). Release reader buffers explicitly before starting the next decode.
- Imports: reject or stream files above a configured byte bound; replace unbounded `readBytes()`
  with size-checked streams; keep PDF/PSD imports strip/row-bounded (PDF path already streams
  strips — preserve that pattern).
- Save/export: stream to destination files instead of building whole-file byte arrays; bound
  compression windows; move SQLite `checkpoint_wal(TRUNCATE)`/`VACUUM`/`optimize` off interactive
  and pressure-critical paths where possible.
- Use `Vec::try_reserve`/bounded buffers for large pixel/tile/export buffers to turn predictable
  large allocations into `Err` paths; keep the largest allocations pre-reserved and reused.

**Acceptance:** opening a 20-layer 4K artwork has a measured peak PSS envelope and succeeds under
a low-available-memory test; oversized imports fail with a clear message instead of OOM; export of
a large document uses bounded memory.

#### P0-4. Make GPU allocations accounted and recoverable

**Change**

- Track actual bytes for every renderer-owned texture and buffer (layer textures, history band,
  rule buffers, stroke/second-stroke textures, caches, previews, brush images) in one accounting
  structure; enforce headroom below both the configured budget and current available memory.
- Wrap risky `create_buffer`/`create_texture` paths in wgpu error scopes; treat device lost /
  uncaptured errors as recoverable canvas failure: release handles, recreate `Gpu`/canvas from the
  durable document, surface a non-fatal message, and never panic.
- Extend `GpuTileBufferCache` (currently used by the desktop native-tile preview) to own its
  buffers transactionally: reserve → create with error scope → on failure roll back the
  reservation; drop evicted handles before creating replacements.
- Validate all texture/buffer dimensions and usage against `wgpu::Limits` before allocation.

**Acceptance:** injected `create_buffer`/`create_texture` failure returns a render fallback or
recreatable canvas error instead of panicking/killing the app; accounted bytes match retained
handles after eviction and trim; active-edit tiles remain admissible under Critical pressure.

### P1 — Structural resilience

#### P1-1. One pressure-aware scheduler for all background work

Apply the pressure state to startup preloading, gallery thumbnails, brush preview generation,
imports, exports, plugin filters, time-lapse encoding, and background saves — not just renderer
tile jobs. Priorities: active stroke > visible canvas render > durable save/journal > active
export > visible prefetch > background thumbnails/preload. Cancel or pause low-priority work at
Moderate/Critical and resume with hysteresis. Preserve the existing `StartupPreloader`
cancellation behavior and extend the same admission token model.

#### P1-2. Bounded compressed disk spill for cold layers/tiles

Add a file-backed compressed store for parked layer copies and evicted decoded tiles:

- Use a dedicated cache directory with a quota (absolute cap and percentage of free space checked
  via `statvfs`/Android `StatFs`), temp-file cleanup, and a persisted manifest or discard-on-start
  policy (since the authoritative document is already in SQLite/artwork storage, losing spill is
  safe).
- Prefer safe `std::os::unix::fs::FileExt::read_at`/`write_at` (`pread`/`pwrite` equivalents) or a
  bounded blob store; only introduce `mmap`/`madvise` in a small audited module if profiling shows
  a need, because the workspace denies `unsafe_code`.
- Park cold layers compressed on disk, keep active viewport tiles/layers RAM-resident, and
  prefetch asynchronously on layer selection with a "restoring" render fallback.
- Compression policy: choose per-layer based on actual compressed ratio (HanaCreate already drops
  copies that do not pack to ≤1/4 raw); consider faster/stronger codecs only if CPU cost stays
  within interactive budget. CSP's exact codec/policy is unresolved, so treat mmap+zlib imports
  as proof of approach, not a spec.
- Spill failures (disk full, read-only cache, quota) must degrade to evict-and-reload-from-source,
  never fail a stroke or save.

#### P1-3. Persist memory-exit counters and adapt the next run

Model CSP's observed `memory_resource_limit_exit_count` naming without assuming its hidden logic:

- On startup, read `ApplicationExitInfo` reasons and persist a counter of low-memory/resource
  exits and the last pre-exit PSS/available-memory sample logged by the app.
- After `REASON_LOW_MEMORY`/`REASON_EXCESSIVE_RESOURCE_USAGE` (or repeated exit for the same
  artwork), start in a conservative mode: smaller initial resident/GPU budgets, preload disabled,
  fewer concurrent layer decodes, skip compressed copies, and open the artwork with reduced
  residency; show a clear notice and allow the user to opt back to normal.
- Keep `openingEndedApp` safety, but let the "anyway" path also use the conservative budget so
  reopening does not immediately repeat the kill.
- Persist a small per-artwork memory ledger so recovery knows which artwork was open and how much
  memory it needed.

#### P1-4. Protect saves/exports across lifecycle transitions

- Save early and incrementally (legacy autosave already exists; ensure native sidecar save is
  triggered on a comparable cadence and before memory-heavy operations), not only on `onStop`.
- On `UI_HIDDEN`/`BACKGROUND`, finish a durable checkpoint before dropping memory; avoid starting
  heavy work when backgrounded.
- For long exports, either keep them in the foreground or run them with a foreground service and
  notification so the system treats the process as active; stream output to disk/MediaStore.
- Make `saveNow`/close idempotent and interruptible without corrupting the last committed
  revision; keep SQLite WAL/checkpoint behavior under the existing crash-recovery tests.
- Bound or surface native `beginStroke` retry loops so resource rejection cannot spin/ANR.

### P2 — Longer-term hardening

#### P2-1. Java heap and bitmap hygiene; evaluate `largeHeap`

- Feed Java heap headroom (`Runtime.maxMemory/totalMemory/freeMemory`), PSS, and low-RAM device
  flag (`ActivityManager.isLowRamDevice`) into the policy.
- Reuse/downsample bitmaps for thumbnails/previews/gallery, release them on `onTrimMemory`
  (`letGoOfPreviews` already does part of this), and prefer `inSampleSize`/streaming decodes for
  imports. Evaluate whether `largeHeap="true"` still helps once native memory dominates; measure
  PSS and GC behavior with and without it rather than assuming. CSP operates without it.
- Cap `Bitmap`/Compress/PNG encode buffers and avoid holding decoded inputs alongside encoded
  outputs.

#### P2-2. Allocator/FFI fault containment

- Audit production `unwrap`/`expect`/macro panics in data-driven paths; keep Clippy denial for
  workspace code and check generated bindings/dependencies.
- Verify Rust panic behavior at the UniFFI boundary (catch panics and convert to typed errors) and
  ensure release builds do not enable `panic = "abort"` for the workspace.
- Use `try_reserve` for large vectors and explicit byte caps on all external inputs (imports,
  plugins, file blobs, decompression limits — `applz4::decode` already takes a limit; keep that
  pattern everywhere).
- Consider a small documented accounting layer around large buffers instead of a custom global
  allocator, given `unsafe_code = "deny"`; if a custom allocator is ever justified, isolate it in
  an audited crate.

#### P2-3. Tests and calibration

- Add deterministic tests that drive each trim level and pressure state against a multi-layer
  legacy canvas and native session, asserting decoded tile bytes, GPU-owned bytes, resident layer
  count, and background job state.
- Add failure-injection tests for `create_buffer`/`create_texture` failure, import size limits,
  disk-full spill behavior, and save kill boundaries (existing SQLite crash-boundary test is a
  good template).
- Build a PSS/peak-RSS benchmark matrix: 20-layer 4K open, stroke session, repeated trim,
  background save, large PSD/PDF import, long export, low-RAM emulation; compare before/after and
  track `REASON_LOW_MEMORY` exits in an emulator/device soak.
- Log a compact memory line at trim/save/exit: available/total, PSS/RSS, owned CPU tiles, owned
  GPU textures/buffers, parked RAM/disk bytes, resident layers, Java heap, background jobs.

## 5. Proposed trim ladder (concrete mapping for HanaCreate)

| Trigger | Policy state | HanaCreate actions |
|---|---|---|
| Normal sample | Normal | Full budgets, up to 2 background tile jobs, preload allowed |
| `RUNNING_MODERATE` (5) or avail ≤ 15% | Moderate | Cancel preload/background thumbs, 1 background job, trim previews/spares, keep active + visible layers |
| `RUNNING_LOW` (10) | Moderate→Critical boundary | Above plus clear decoded tiles, drop non-visible caches, park layers above reduced budget, cancel imports/preloads |
| `RUNNING_CRITICAL` (15), `onLowMemory`, or avail ≤ 6%/absolute floor | Critical | 0 background jobs, drop all non-active layer textures, shrink budgets 50%, release brush/preview/kept buffers, pause non-essential work, trigger durable save |
| `UI_HIDDEN` (20) / `BACKGROUND` (40) | Background | Durable checkpoint, then release GPU canvas/caches/spare buffers and preview bitmaps; keep storage-only state |
| `COMPLETE` (80) | Emergency | Release every evictable CPU/GPU buffer and RAM-parked copy; keep durable document/journal only; restore lazily from storage |
| Allocation error / `onLowMemory` failure fallback | Emergency | Stop admitting new work except save/journal, show recoverable notice, attempt reload from durable state |

Note: numeric trim constants are not severity-ordered (`UI_HIDDEN` 20 is greater than
`RUNNING_CRITICAL` 15), so use explicit branches/severity mapping rather than a single `>=`
threshold.

## 6. Evidence index and limits

- CSP APK: `Databases/base.apk`; extracted native library `extracts/csp-native-lib.so`.
- Useful CSP addresses: trim export `0x7abf868`, callback pointer global `0xbc10c28`, handler
  `0xac02cd4`, pointer install/clear `0xac01dbc`–`0xac01dcc`, handler setup `0xac01cf4`, pressure
  update `0xac022d0`, manager mutex `0xbcb60ec0`, memory sampler `0xa29eda0`, `/proc` parser
  `0xa29f118`, swap pool constructor `0xaedc70c` with vtable `0xb9dfcf8`.
- HanaCreate files referenced: `android/app/src/main/AndroidManifest.xml`,
  `.../MainActivity.kt`, `.../canvas/CanvasViewModel.kt`, `.../canvas/HanaSession.kt`,
  `.../canvas/StartupPreloader.kt`, `.../AppLog.kt`,
  `crates/core/src/lib.rs`, `crates/core/src/layers.rs`,
  `crates/hanacreate-renderer/src/lib.rs`, `crates/hanacreate-session/src/lib.rs`,
  `crates/hanacreate-storage/src/sqlite.rs`, `crates/gpu/src/canvas.rs`.
- Limits: JADX package/class inspection and broad class search exceeded the 33,554,432-byte
  output ceiling; full Ghidra analysis of the 195 MB library timed out. CSP swap policy,
  compression choice, quotas, `memory_resource_limit_exit_count` use, and `w21` semantics remain
  unresolved. No on-device PSS/LMK measurement was done in this pass; absolute threshold values
  should be calibrated with benchmarks and device soak tests.
