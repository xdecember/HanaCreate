# Startup workload and resource preloading

## Current Android behavior

`MainActivity` starts preparation after the first content frame. `StartupPreloader` runs on a dedicated low-priority dispatcher, checks available memory before and after GPU initialization, then bounds brush-library preparation to the memory budget returned by the Rust policy. It does not delay startup by a fixed timer.

The workload profile is stored in app-private SharedPreferences. It retains at most 16 brush identities, 8 tool families, and 5 logarithmic canvas-zoom buckets. Counts are bounded. Cold-start-to-first-frame, process-start-to-first-stroke, and native Standard Paint preview latency use separate exponentially weighted moving averages. The profile contains no artwork pixels or document contents.

Android memory-pressure callbacks cancel speculative preparation. The next foreground opportunity can retry. Native document data remains authoritative and is not part of this cache policy.

## Existing resource ownership

- `warmGpu()` creates the existing legacy GPU device and its canvas pipelines. It is idempotent while that device is held.
- `prepareBrushesBounded()` currently loads the brush library as a whole if its serialized size fits the admitted budget. It cannot warm a selected brush subset.
- `HanaCreateSession` owns decoded tile cache residency and evicts those derived buffers through `RendererResourceManager`. The Android primary canvas is not yet driven by that native renderer, and the gallery does not yet hold native document sessions for viewport tile warming.
- Gallery metadata is already read by `CanvasViewModel.refreshGallery()` through `ArtworkStore.list()`.

## Why workload-guided warming is staged

The profile now records observed brush identities, paint/erase/smudge tool families and zoom-density buckets, but it does not pretend that those records are already selective warmup commands. The current Rust APIs expose whole-library preparation and whole-device GPU initialization. They do not expose safe per-brush or per-pipeline preparation handles. The native tile cache is also not the primary Android canvas yet.

The next implementation boundary is therefore explicit:

1. Add a Rust brush-library API that warms selected brush programs without changing brush set/index identity or eagerly loading every brush.
2. Expose renderer pipeline-family preparation through the native renderer, with stable shader/program version keys. Keep GPU resources disposable and memory-budgeted.
3. Once Android's primary canvas uses `HanaCreateSession`, persist the last viewport and use its visible tile coordinates and observed density buckets for bounded prefetch. Prefetch must be lower priority than visible tiles and cancellable on pan, zoom, input, or memory pressure.
4. Keep document metadata prefetch separate from artwork decoding. The gallery already loads metadata; open the most recently used document only when that does not delay the first interactive frame.
5. Benchmark cold start, time to first stroke, stylus-to-present p50/p95/p99, cache hit rate, and peak memory on real Android hardware. Native preview timing is not a substitute for primary-canvas stylus-to-present latency.

## Safety rules

- Input collection and committed document edits never wait for speculative preload.
- A preload may be repeated after cancellation or process restart without changing document state.
- Cache eviction may drop only derived CPU/GPU resources, never authoritative stroke or document data.
- Memory pressure cancels speculative work before it reduces quality for visible content.
- A density bucket describes an observed zoom range, not permission to lower the quality of the active viewport.
