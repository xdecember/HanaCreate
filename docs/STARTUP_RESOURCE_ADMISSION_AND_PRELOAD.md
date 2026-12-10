# Startup resource admission and preload

## Goal

Reduce contention during startup and the first interactive canvas frame. The target is not the shortest isolated preload duration. It is less interference between UI composition, storage reads, brush-library decoding, GPU device/pipeline creation and the first artwork open.

## AZenith reference

The local AZenith checkout is at `~/Projects/GitReferences/AZenith` and the upstream project is [AZenith](https://github.com/Liliya2727/AZenith), licensed under Apache-2.0. Its game-preload path detects a configured foreground game, waits five seconds, then starts a detached worker. The worker resolves the app's native-library directory (or split-APK directory) and invokes a vmtouch-derived utility with a configurable maximum file-size budget to touch file-backed pages.

HanaCreate adapts the scheduling shape, not AZenith's privileged Android/root service or game-process policy. The five-second quiet period lets launch and first-frame work settle. The work is optional, serialized and low priority. It runs only while HanaCreate remains foregrounded on the gallery and no artwork is opening. Android memory headroom is checked before GPU preparation and again before brush preparation. If the app leaves the gallery, is backgrounded, or memory headroom falls below twice Android's low-memory threshold, the remaining speculative work is skipped and can be retried on a later foreground visit.

The useful transferable idea is warming resources ahead of demand without letting speculative work compete equally with the active workload. HanaCreate does not import vmtouch's `mlock` behavior: pinning pages would compete with the canvas, decoded artwork and GPU allocations, and Android already manages page-cache residency.

## HVS and dXNU resource model

The HVS feature map assigns AH-ARS admission, defer/reject, resource budgets, queue priority, concurrency and pressure adaptation. Its AH-T boundary explicitly keeps storage I/O, decode and policy inference out of frame-critical paths. dXNU decision 0004 separates resource domains, requires budgets to be labelled as enforced or advisory, and keeps policy advice distinct from the OS mechanism that enforces resource limits.

Applied here:

- Foreground input, rendering and active artwork opening outrank speculative preparation.
- One process-local preload lane prevents startup preparation from fanning out into competing CPU and I/O jobs.
- Speculative user-library loading has a 32 MiB source-file admission cap; larger libraries are left for the normal on-demand path.
- The lane runs at minimum Java thread priority and waits five seconds after the first frame.
- Admission uses Android's system-wide `availMem` and `threshold`; this is a coarse system-pressure signal, not a per-process memory budget or a hard reservation. Kotlin reads those platform metrics and calls the Rust UniFFI function `startupPreloadMemoryAdmitted`; Rust crosses one narrow C ABI function into Zig, which owns the deterministic threshold decision. The Zig policy rejects a zero threshold and admits only when available memory is at least twice the low-memory threshold.
- The normal GPU and brush-loading paths remain authoritative if preparation is skipped or incomplete.
- Android remains responsible for page-cache reclaim and memory enforcement. HanaCreate does not change governors, cgroups, system properties, process priorities outside its own worker, or kernel policy.

## Current implementation

`MainActivity` schedules preparation only after the decor view has drawn. `CanvasViewModel` supplies a continuation predicate that requires the app to remain in the foreground, on the gallery, and not opening an artwork. `StartupPreloader` waits five seconds, asks the Zig admission policy (through Rust/UniFFI) whether memory headroom is sufficient, and serially calls:

1. `core.warmGpu()` to create the shared GPU device and canvas pipelines.
2. `core.prepareBrushesBounded(brushesDir, 32 MiB)` to load the brush library into its existing process cache. Shipped brushes are initialized as usual; speculative loading of the active user-library file is skipped when that file exceeds 32 MiB. Normal on-demand brush loading remains unchanged.

Memory admission is rechecked between the two phases. The policy lives in `crates/core/zig/preload_policy.zig`; `crates/core/build.rs` compiles it as a small static library for the selected Android ABI. The Rust wrapper contains the only unsafe call and exposes a safe UniFFI boolean to Kotlin. `tools/test-startup-preload-policy.sh` runs the Zig boundary tests and cross-compiles both supported Android ABIs. The worker uses one daemon thread at minimum Java priority. A skipped or interrupted attempt releases its one-shot gate so a later foreground visit can retry. Successful preparation remains one-shot for the process.

## Boundaries and qualification

- No page locking, forced cache residency, eviction, root access or system-property changes.
- No preloading of every HDR environment, artwork, thumbnail, plugin or brush preview.
- No HVS repository dependency; this is an application-local scheduling policy.
- The memory gate observes system-wide available memory; it does not measure HanaCreate PSS, GPU/VRAM use, storage pressure, thermal headroom or CPU saturation. Zig implements only the deterministic admission rule; it does not own scheduling, Android metrics, resource enforcement or a complete AH-ARS implementation.
- The GPU call is synchronous and cannot be preempted once entered. The continuation check prevents starting the next phase after the user leaves the gallery, but does not interrupt an in-progress driver/device initialization. The brush-library byte cap bounds the source JSON admitted for speculative decode, not the total memory occupied by referenced images.
- Measure first frame, first artwork open, brush-library warm time, GPU initialization time, peak PSS/RSS, page faults and frame-time percentiles on the SM-P610 and lower-memory devices. Compare disabled/enabled under cold and warm cache conditions and under memory pressure.
- Expand preload targets only when they reduce user-visible stalls without worsening frame-time tails, memory pressure, battery use or first-frame latency.

## Intended resource model

Foreground input/render and an active artwork load outrank speculative preparation. Startup preparation is low-priority, serial and optional. Artwork decode, time-lapse reconstruction, large-picture generation and export should use separate bounded queues with byte-based admission and cancellation; they must not share an unbounded worker pool or hold resources needed by the render thread.
