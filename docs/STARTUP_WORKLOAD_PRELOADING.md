# Startup workload and resource preloading

## Current Android behavior

`MainActivity` starts preparation after the first content frame. `StartupPreloader` runs on a dedicated low-priority dispatcher, checks available memory before and after GPU initialization, then bounds brush-library preparation to the memory budget returned by the Rust policy. It does not delay startup by a fixed timer.

The workload profile is stored in app-private SharedPreferences. It retains at most 16 brush identities, 8 tool families, and 5 logarithmic canvas-zoom buckets. Counts are bounded. Cold-start-to-first-frame, process-start-to-first-stroke, and native Standard Paint preview latency use separate exponentially weighted moving averages. The profile contains no artwork pixels or document contents.

Android memory-pressure callbacks cancel speculative preparation. The next foreground opportunity can retry. Native document data remains authoritative and is not part of this cache policy.

## Existing resource ownership

- `warmGpu()` creates the existing legacy GPU device and its canvas pipelines. It is idempotent while that device is held.
- Android now calls `prepareRecentBrushesBounded()`. Rust reads the persisted tool, pinned/recent, per-set and QuickMenu brush coordinates, then streams the library one set at a time and reconstructs at most 12 selected brushes. It preserves their saved set/index identities and warms only their shape/grain pictures (including dual-brush parts) on the existing low-priority picture worker. The serialized library file must fit the admitted budget; the selected brush count is capped at 64. The older whole-library API remains for opening an artwork that needs the complete library.
- `HanaCreateSession` owns decoded tile cache residency and evicts those derived buffers through `RendererResourceManager`. The Android primary canvas is not yet driven by that native renderer, and the gallery does not yet hold native document sessions for viewport tile warming.
- Gallery metadata is already read by `CanvasViewModel.refreshGallery()` through `ArtworkStore.list()`.

## Why workload-guided warming is staged

The profile's brush identities now feed selective brush-image warming. The profile's tool-family and zoom-density observations are still telemetry only. GPU initialization remains all-at-once: `Gpu::prepare_canvases()` calls `Pipelines::new()`, which builds the shared layouts and all canvas pipeline families into one `Pipelines` value. Exposing per-family labels without splitting those shared dependencies would still compile everything and would misrepresent the work. The native tile cache is also not the primary Android canvas yet.

The next implementation boundary is therefore explicit:

1. Complete Rust/Kotlin binding generation and runtime verification for the selected-brush API; measure its actual decode and memory cost on Android.
2. Split `Pipelines` into independently owned, lazily initialized groups around shared bind-group layouts. Give each group a stable version derived from its shader sources, layout contract and relevant GPU capability key; expose explicit prepare/query APIs through the native renderer.
3. Once Android's primary canvas uses `HanaCreateSession`, persist the last viewport and use its visible tile coordinates and observed density buckets for bounded prefetch. Prefetch must be lower priority than visible tiles and cancellable on pan, zoom, input, or memory pressure.
4. Keep document metadata prefetch separate from artwork decoding. The gallery already loads metadata; open the most recently used document only when that does not delay the first interactive frame.
5. Benchmark cold start, time to first stroke, stylus-to-present p50/p95/p99, cache hit rate, and peak memory on real Android hardware. Native preview timing is not a substitute for primary-canvas stylus-to-present latency.

## Safety rules

- Input collection and committed document edits never wait for speculative preload.
- A preload may be repeated after cancellation or process restart without changing document state.
- Cache eviction may drop only derived CPU/GPU resources, never authoritative stroke or document data.
- Memory pressure cancels speculative work before it reduces quality for visible content.
- A density bucket describes an observed zoom range, not permission to lower the quality of the active viewport.
