# HanaCreate Standard Paint and Rendering Architecture

Status: native Standard Paint model, CPU/GPU rendering prototype, bounded tile scheduler, streaming export, and SQLite/HNCREAT1 storage prototypes are implemented and tested. The native editing session is independently usable in Rust. Android still runs the legacy canvas session for drawing and saving. Kotlin owns one native session per open artwork through `native_session_bridge`, sends completed pen strokes to it, shows its CPU render as a small preview, and saves a `native.session.sqlite` revision when the artwork is backgrounded or left.

## 1. Product contract

A Standard layer is a first-class, procedural painting document concept. It is not a Hybrid layer
with a different name. Its retained paint program is authoritative. Raster tiles, mip levels,
GPU textures and previews are derived data that can be evicted and rebuilt.

The user-visible contract is:

- Input sampling continues independently of renderer throughput.
- A renderer that falls behind may show an older frame temporarily; it must not stall the hand.
- A failed GPU allocation changes rendering quality or scheduling, not whether a stroke is accepted.
- A document can be rendered at a requested output size without first materializing a full-canvas
  bitmap in memory.
- The document reports whether its retained content is scaleable, pixel-native or mixed.

## 2. Standard Paint content

The document graph distinguishes:

| Layer type | Authoritative content | Resolution behavior |
|---|---|---|
| Standard Paint | Procedural paint operations and explicit pixel-operation boundaries | Scaleable until a pixel-native boundary is introduced |
| Raster | Pixel data | Pixel-native |
| Vector | Explicit geometric scene | Scaleable |
| Hybrid | Mixed raster and vector content | Mixed or scaleable when it contains only vector operations |
| Adjustment | Parameters and sampling semantics | Depends on logical-unit versus pixel-radius behavior |
| Group | Child layers and hierarchy | Derived from children |

A Standard Paint operation must preserve enough information to replay the operation:

- Stable brush identity and brush-definition version.
- Versioned brush program / node graph.
- Brush parameters and deterministic random seed.
- Ordered input samples with canvas-space position, pressure, tilt, orientation and timestamp.
- Operation transform and compositing semantics.
- Explicit pixel-native effects and the point at which they enter the paint history.

Large sample streams, brush definitions and parameter sets should be immutable content-addressed
objects. The layer graph references those objects. A render checkpoint is also content-addressed,
but is marked as derived and is never the only surviving representation of the artwork.

The document model now has a distinct `StandardPaintContent` variant and typed Standard Paint operations. Procedural strokes carry a versioned `HSTROKE1` payload containing the immutable brush program snapshot, brush identity and version, fixed-point brush parameters, deterministic seed, transform, linear color, per-stroke blend mode, and ordered pressure/tilt/azimuth/timestamp samples. Payload version 3 records the blend mode; version 1 and 2 payloads remain readable as Normal, and cannot be re-encoded with a non-Normal mode. The engine validates and content-addresses those payloads, commits them transactionally, and publishes immutable snapshots. The complete `.hanacreate` file-format version/migration policy remains provisional until storage benchmarking and compatibility review are complete.

## 3. Procedural brushes and shader execution

Do not make raw GPU shader source the canonical brush document format. It would tie saved artwork
to a shader language, GPU feature set, driver behavior and compiler implementation.

Use a versioned, typed brush program (a constrained node graph or bytecode) as the portable source
of truth. It describes stamp placement, coverage, texture, color response, opacity, grain, spacing,
dynamics and other brush behavior. The renderer compiles or interprets that program for its
available backends:

1. A CPU reference evaluator defines the semantics and is the correctness oracle.
2. A WGSL/GPU evaluator accelerates interactive rendering.
3. A future Zig kernel may accelerate CPU-side geometry, sampling or codecs where profiling
   demonstrates a benefit; it is not a second owner of document semantics.

A procedural brush can be evaluated at a different output density because its geometry and brush
program are retained, rather than because a shader magically restores detail that was discarded.
Randomness must be seeded and tied to the operation. Brush and evaluator versions must be recorded
so a future engine can migrate or replay older work.

### Pixel-dependent operations

Smudge, wet mixing, liquify and arbitrary pixel filters depend on neighboring image values or
simulation state. They are not automatically scale-independent.

Treat these as explicit operations with declared sampling semantics. They can either:

- run a deterministic simulation at a declared logical sampling density and be replayed at a new
  output density, if the algorithm supports it; or
- introduce a pixel-native boundary with a checkpoint and an explicit resolution capability.

Do not label an operation Scaleable merely because it is implemented in a shader. The capability
comes from the retained algorithm and its sampling contract.

## 4. Dynamic tile resolution

Use a logical canvas coordinate system independent of output pixel dimensions. Tile coordinates
are expressed in logical canvas space; a tile may have multiple derived density levels.

The renderer maintains a bounded pyramid of tile variants:

- Highest density around the active stylus / zoom focus.
- High-density tiles for the visible viewport.
- Lower-density previews for nearby or distant regions.
- No decoded or GPU-resident tile for regions that are not needed.

A tile-cache key must identify the source document revision (or operation prefix), layer, logical
tile coordinate, density level, pixel format and color transform. A stale tile must never be shown
as if it belonged to a newer revision.

Tile size (for example 256, 512 or 1024 pixels) is an implementation/profile choice, not a
semantic property of the artwork. Choose it through device profiling; allow different CPU decode
and GPU upload sizes if that improves memory behavior.

On memory pressure, evict GPU textures first, then decoded CPU tiles, lower the requested LOD, or
schedule regeneration in the background. The authoritative paint program remains available. A
working-set allocation failure must not reject an ordinary paint operation.

## 5. Export is a render target, not a canvas readback

PNG, JPEG, HEIC and other export formats use the same document renderer with a target
`RenderSpec`:

- output width and height (or physical dimensions and DPI),
- color profile and transfer function,
- bit depth / pixel format,
- alpha handling,
- quality and encoder options.

The renderer computes the needed tiles at the export density. It sends bounded tile or scanline
buffers to an encoder; it does not allocate one full-canvas RGBA buffer. Encoders may require
scanline order, so a bounded row band can be assembled from tiles. HEIC and platform-specific
formats are encoder adapters, not special document-rendering paths.

This also supports 16:9, 4:3, 1920x1080, 3840x2160 and physical sizes such as 30x20 cm at 300 DPI.
Canvas aspect/extent and output resolution are separate values. Export resolution does not rewrite
the retained source.

## 6. Concurrency and ownership

Use a single-writer document-editing owner and immutable published revisions:

1. Android input converts MotionEvents to timestamped pen samples.
2. Input ingestion appends samples to a per-stroke buffer / command queue and returns. It never
   acquires a renderer or GPU lock.
3. The document actor consumes stroke and edit commands, commits domain changes and publishes an
   immutable revision.
4. Render workers consume a revision plus a render request. They do not mutate the document.
5. GPU resources are cache entries keyed by revision and render parameters. They can be dropped at
   any time and recreated.

The queue must be bounded by a policy that protects active stroke samples (spill or apply backpressure
to rendering/background work rather than silently dropping samples). Renderer lag is allowed;
input loss and document corruption are not.

## 7. Native storage: compare before committing the format

The current HNCREAT1-backed implementation has useful content addressing, deduplication,
verification, atomic publication and a streaming package writer that reads one object at a time
from `StreamObjectSource`. The bridge still materializes each layer's full pixels and all tile
payloads in memory, and each save rebuilds the package, so it is not yet the desired incremental
working store.

Three viable designs:

| Design | Strengths | Costs / risks |
|---|---|---|
| Improve HNCREAT1 into a streaming append-only container | Portable, compact, explicit format, sequential verification | Must implement crash-safe append/commit, index recovery, random access, object reclamation and concurrent readers |
| SQLite as the native `.hanacreate` database | ACID transactions, incremental object insertion, indexes, random reads, snapshot metadata, mature recovery | WAL/checkpoint and compaction policy; database page overhead; schema migrations and SQLite integration |
| SQLite working database plus HNCREAT1 interchange/backup | Fast local editing and a stable portable interchange path | Two persistence paths and migration/verification work |

**Recommendation after the first bake-off:** use SQLite as the active working-document and revision
store, while retaining HNCREAT1 as the compact streaming package/interchange candidate. This is a
provisional choice based on sparse raster-object workloads: the SQLite implementation was notably
faster for one-tile edits, while HNCREAT1 produced smaller package files and opened faster. Keep the
storage API independent of SQLite and repeat the measurements on real brush-heavy documents,
including peak memory, WAL growth, crash recovery, compaction, and history retention before freezing
the `.hanacreate` format.

A candidate SQLite schema:

- `meta`: format version, document identity, current revision and color profile metadata.
- `objects`: content hash algorithm, digest, object kind, codec, uncompressed length and compressed
  payload; primary key is (algorithm, digest).
- `revisions`: revision ID, parent ID, timestamp, label and serialized immutable document graph.
- `revision_objects`: references from each revision to its objects, for history accounting and GC.
- Optional `brushes`: installed brush metadata; brush definitions referenced by documents remain
  immutable objects.

Write objects, the new revision and the current-revision pointer in one transaction. Stream large
object payloads into SQLite rather than building full compressed copies in memory. Use WAL for
concurrent readers only with a measured checkpoint policy; checkpoint on safe lifecycle boundaries
and cap WAL growth. Garbage-collect objects unreachable from retained revisions. Compact only when
the expected recovered space justifies the I/O cost.

### First measured bake-off (2026-12-10)

The `hanacreate-storage` example compared the SQLite revision store with the streaming HNCREAT1
package using sparse synthetic 256×256 raster tile objects. The fixture contained 11 objects at
1920×1080 (2.5 MiB uncompressed) and 35 objects at 3840×2160 (about 8.5 MiB uncompressed). Timings
below are one run per operation on the development host; they are a baseline, not a
statistical benchmark.

| Workload | HNCREAT1 | SQLite |
|---|---:|---:|
| 1920×1080 first save | 179.4 ms | 33.0 ms |
| 1920×1080 one-tile edit | 208.0 ms | 32.6 ms |
| 1920×1080 open | 0.31 ms | 2.17 ms reopen |
| 1920×1080 package/file size | 2.36 MB | 2.95 MB |
| 3840×2160 first save | 561.4 ms | 815.1 ms |
| 3840×2160 one-tile edit | 657.9 ms | 53.6 ms |
| 3840×2160 open/reopen | 0.47 ms | 0.93 ms |
| 3840×2160 package/file size | 8.67 MB | 9.27 MB |

Both backends deduplicated unchanged content (10 of 11 objects and 34 of 35 objects, respectively).
HNCREAT1 rewrote the package on one-tile edits (one new object plus package publication); SQLite
inserted only the new object/revision and had much lower edit latency. SQLite's on-disk footprint
was about 25% larger at 1920×1080 and 7% larger at 4K in this fixture. Object-read latency was
similar (about 2.5–3.9 ms).

The current fixture does **not** measure peak memory, write-amplification under sustained sessions,
WAL checkpoint costs, power-loss recovery, long-history garbage collection, or procedural stroke
payload workloads. SQLite is therefore the preferred working-store prototype, not a frozen final
format decision. HNCREAT1 remains the portability/streaming alternative pending those tests.

Do not persist GPU textures or ordinary LOD cache tiles in the authoritative document database.
They are disposable caches. Persisted checkpoints are optional replay accelerators and can be
recreated from the retained operation graph.

## 8. Version History

Version History is a revision graph over immutable document snapshots, not a Git interface.

- A save creates a new revision whose parent is the previous current revision.
- A restore creates a new revision from the selected historical document; it does not erase the
  newer history.
- Labels and timestamps belong to revisions.
- Storage size distinguishes the revision's logical references from the unique bytes retained by
  the whole document history.
- Deleting a revision updates the graph and only garbage-collects objects no remaining revision
  references.
- Preview and compare use the renderer against two immutable revisions.

Place the entry in Actions > Canvas directly below Canvas Information, as requested.

The SQLite revision/history API is implemented (list summaries, inspect revisions, label, delete,
restore as a new revision, and history storage accounting). The Android Version History entry and
screen are **not yet wired**: `CanvasViewModel` still owns the legacy UniFFI `CanvasSession` for
drawing and saving, while the native `HanaCreateSession` is exposed through `native_session_bridge`
as a side-by-side session that captures completed strokes and persists `native.session.sqlite`. A
Version History panel attached to the native store would list revisions the user's artwork does not
produce. Do not show a disconnected history panel or fake history rows; finish the canvas and
persistence cutover first.

## 9. Delivery gates

1. **Document contract:** Standard Paint is distinct from Hybrid; operation payloads are typed and
   versioned; scaleability is derived from operation semantics.
2. **Renderer prototype:** CPU reference brush evaluator and GPU evaluator agree on test fixtures;
   dynamic LOD tiles regenerate from the same retained source.
3. **Export prototype:** stream 1920x1080 and 4K exports through bounded memory without a
   full-canvas readback.
4. **Storage bake-off:** compare SQLite and streaming HNCREAT1 for save latency, reopen latency,
   peak memory, package size, crash recovery, random tile access and history retention.
5. **Session prototype:** create, paint, save, close and reopen Standard Paint without
   `procraft-core`, `procraft-engine` or `procraft-gpu`.
6. **Android integration:** only after the native session and renderer meet the input-independence
   contract.

## 10. Non-goals for the first implementation

- Do not make every brush procedural at any cost; preserve pixel-native semantics when the tool
  fundamentally requires them.
- Do not treat a GPU shader as a substitute for a retained document model.
- Do not require every tile to exist at maximum resolution.
- Do not force the user to choose a storage engine; keep the file format behind the native storage
  API.
- Do not make the native session the Android drawing path before the input, render and persistence gates pass. Owning a session beside the legacy canvas is allowed; painting into it for the user is not.

## 11. Verified Android migration boundary (2026-12-10)

The Android drawing route has been traced in source:

`CanvasSurfaceView.onTouchEvent(MotionEvent)` -> `route()` -> UniFFI `CanvasSession.touchDown/touchMoves/touchUp/touchCancel` -> `procraft-core::CanvasSession` -> legacy `procraft-engine` stroke builder and `procraft-gpu` canvas.

The Kotlin view already collects Android pointer identity, tool type, pressure, tilt, azimuth, timestamps and historical/batched samples. The existing Rust session also has a non-blocking queue for `stroke_add` when its shared state is busy. However, `stroke_begin` and `stroke_end` take the shared session lock; the current path is therefore not yet the desired independent input-ingestion owner. Do not describe the Android path as migrated.

The new Rust workspace currently provides:

- `hanacreate-document`: typed, versioned brush programs and retained stroke payloads.
- `hanacreate-engine`: transactions, undo/redo, immutable render snapshots and a bounded retryable input queue.
- `hanacreate-renderer`: CPU reference brush evaluator, WGSL stamp kernel, tile-density planning/scheduling and bounded scanline export.
- `hanacreate-storage`: package storage and SQLite revision/object storage.
- `hanacreate-session`: headless session composing engine, renderer and SQLite.
- `hanacreate-bridge`: legacy raster/package adapter.

The headless acceptance path is covered by Rust integration tests, including paint -> render -> save -> close -> reopen -> render at a different density. GPU stamp execution is covered by a headless wgpu test. The Android UniFFI surface exposes `NativeStandardPaintSession`. `CanvasViewModel` opens one for each artwork it opens, keeps it for the artwork's lifetime and closes it when the artwork is left. Every stroke the pen ends on the canvas goes to the session, its window points turned into the artwork's pixels by the core's `canvas_point`, the one map the canvas itself draws with, and the canvas screen shows the session's own render of it, a whole-canvas tile from `render_tile_rgba16`, at the top right. The map and the render run off the touch thread, and the render is replaced once the session has taken the stroke. The stroke keeps the paint colour and is drawn at the least width that still reads on the card, because the pen's own width is under a pixel at that size. The session writes its own `native.session.sqlite` revision in the artwork folder when the artwork is backgrounded or left, and reopens it on the next open. An artwork with an older `native.hanacreate` sidecar opens that file. The legacy canvas stays the drawing and saving path for the user. Gestures of two or more pointers, cancelled touches and the samples a tool consumes for itself do not reach it.

### Migration constraints found

1. `crates/core/src/native_file.rs` is a compatibility adapter over the legacy canvas. It reads each legacy layer into full-canvas pixels, converts them to the native package, keeps masks and clipped layers, and refuses filter and plugin layers. It is not the final native session integration.
2. `CanvasViewModel` currently constructs the UniFFI legacy `CanvasSession`; `CanvasSurfaceView` attaches its surface and forwards touch events to it.
3. The new `HanaCreateSession` is a separate headless Rust session and does not yet own an Android `Surface`, pen input stream or app lifecycle.
4. The installed Android package is currently version `0.0.7-beta`. A device smoke test of that installed package is not evidence that the new Rust session is active.

### Required Android cutover sequence

1. Add a UniFFI adapter owned by `procraft-core` that exposes a HanaCreate session without leaking Rust implementation types. Done in `native_session_bridge`; Kotlin owns one session per open artwork.
2. Map Android MotionEvent samples to logical canvas coordinates and the retained `StrokeSample` fields. Preserve pointer ID, tool type, pressure, tilt, azimuth and monotonic event time.
3. Make input submission non-blocking and lossless under queue pressure. Kotlin must retain and retry the returned unsent suffix before later events; cancellation and lifecycle teardown must be explicit.
4. Keep the legacy renderer active only as a controlled fallback or comparison path while native CPU output is validated. Do not draw both engines into the same authoritative artwork.
5. Attach an immutable render snapshot to the Android render thread. A stale render may be skipped; input must not wait on GPU work.
6. Persist the native session directly through SQLite. Do not round-trip through the full-canvas `hanacreate-bridge` adapter.
7. Gate default activation on pressure/tilt input, undo/redo, blend modes, layer operations, save/reopen, lifecycle interruption, memory pressure and export tests on the actual Android device.

### Device test observation

The separate debug test package is gone. A device check runs on the main package, which now owns the native session beside the legacy canvas, so it exercises the app the user has.

The Android canvas still runs the legacy `CanvasSession` drawing and saving route. Kotlin sends each completed single-pointer stroke to the native session and shows its CPU render as a 320 px preview in the corner, so this proves ownership, persistence and stroke capture, not native Standard Paint as the drawing path. Tilt, azimuth, pointer identity and real event times are still dropped, and the full-window renderer is not attached.

## 12. Verification and storage benchmark (2026-12-10)

The current native Standard Paint milestone passed the focused test script:

- 97 Rust tests passed in one `cargo test --locked` run of the document, engine, renderer, session,
  storage and bridge crates on 2026-12-10, including the GPU stamp-kernel execution and the
  requested-size scanline renderer tests.
- Clippy passed for those six crates with warnings denied.
- The Android assembleDebug task built and installed the arm64-v8a debug APK.
- The arm64 APK compiled and installed. scrcpy secondary-display launch was attempted, but the interactive host session did not remain active. The native session's stroke capture and persistence still need an on-device check; its preview is not the drawing path.
- `cargo test --locked --workspace` was attempted as a broader cross-workspace check, but its cold compile of Naga/wgpu and the legacy engine exceeded the tool window before tests started. It was stopped after targeted HanaCreate tests/clippy had already passed.

### Storage bake-off results

Three consecutive runs of `cargo run --locked -p hanacreate-storage --example storage_bakeoff`
used sparse 1920x1080 and 3840x2160 documents with 10 and 34 distinct 256x256 RGBA8 tile
objects. The second revision changed metadata only; the third added one tile. The following are
medians from those three runs on the development host's connected Linux host (not Android device storage):

| Measurement | 1920x1080 HNCREAT1 | 1920x1080 SQLite | 3840x2160 HNCREAT1 | 3840x2160 SQLite |
|---|---:|---:|---:|---:|
| First save | 165 ms | 35 ms | 577 ms | 864 ms |
| Metadata-only next revision | 172 ms | 193 ms | 621 ms | 12 ms |
| Open/reopen | 0.27 ms | 1.19 ms | 0.47 ms | 1.18 ms |
| File bytes after metadata revision | 2,364,588 | 2,945,024 | 8,665,894 | 9,269,248 |
| One-tile append save | 202 ms | 28 ms | 681 ms | 32 ms |

Both backends reused all unchanged tile objects for the metadata-only revision. For the one-tile
edit, HNCREAT1 reused 10/34 objects and wrote one; SQLite reused 9/33 and inserted one. The
metadata-only SQLite 4K result was unusually fast (12 ms in two runs, 24 ms in one), while its
first 4K save varied from 726 ms to 2.59 s. This shows that storage timings are sensitive to
cache and I/O state; report medians and ranges rather than one-run claims.

This is a synthetic sparse-raster benchmark. It excludes Android flash, crash recovery, concurrent
readers, large appended brush payloads, peak resident memory, WAL growth over long sessions and
compaction. HNCREAT1 produces smaller files and opens faster; SQLite is substantially faster for
one-object incremental edits and metadata-only revisions after initial population. Keep both behind
the storage API and do not freeze the active document format from this benchmark alone.

### Real layered canvas save measurement (2026-12-20)

`crates/core/examples/real_canvas_save.rs` prepared `Resources/Illustration2.clip` through
`import_clip` and saved its five 4961x7016 layers through `hanacreate-bridge` and
`hanacreate-storage`. The fixture has 696,127,520 bytes of decoded layer pixels (664 MiB). The
bridge produced 544 distinct tile objects with 141,191,168 plain bytes, and the package was
3,356,226 bytes. Three runs of the dev-profile binary on the AArch64 Linux development host gave
these medians:

| Measurement | Median | Range |
|---|---:|---:|
| Layer packing | 21,260 ms | 21,023 to 21,828 ms |
| Streaming package save | 15,881 ms | 15,854 to 15,975 ms |
| Peak process RSS after packing | 692,148 KiB | 691,376 to 692,196 KiB |
| Peak process RSS after saving | 695,120 KiB | 694,100 to 695,200 KiB |

Peak process RSS is Linux `VmHWM`. It includes reading and decoding the layer PNGs and keeping the
full layer buffers alive during the save, as the desktop `export_hanacreate` path does. Saving added
about 2.9 MiB over the post-pack peak because the package writer holds one tile object buffer at a
time. These numbers are from the dev profile and do not measure release builds, Android storage,
WAL growth, or the SQLite sidecar. The example also bypasses the desktop refusal of plugin layers
so that it can measure the vector-layer raster projections; it is not a claim that the desktop app
currently saves `Illustration2.clip` as a native document.

### Input-path hardening

The engine now rejects brush templates with version zero before activation, enforces the document
format's two-million-sample limit while appending live input (rather than only when encoding at
stroke end), propagates rollback failure explicitly, and removes newly inserted stroke payloads
when a commit fails without deleting a pre-existing deduplicated object. Regression tests cover
these cases.
