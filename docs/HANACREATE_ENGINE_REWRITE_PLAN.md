# HanaCreate native engine rewrite

Status: native document/session/storage foundations and Android sidecar integration are implemented, but the visible Android canvas remains legacy-owned. See [NATIVE_CANVAS_MIGRATION_STATUS.md](NATIVE_CANVAS_MIGRATION_STATUS.md) for the verified P0/P1 migration state and acceptance gates. The desktop app saves and opens `.hanacreate` files through the bridge. A `.hanacreate` save keeps masks and clipped layers. It refuses an artwork holding a filter layer or a plugin layer instead of writing it without them; `.procraft` still keeps all of them.

Reference state: upstream moved to `bearcraft-studios/procraft` on 2026-12-03; PRs, selected commits and the latest release tag are fetched into `refs/hanacreate/procraft/*` by `tools/refresh-procraft-reference.sh`. Latest upstream tag: `v0.0.9-beta-nightly.20261219.1` (2026-12-19, `b06e51f8`). The 2026-12-22, 2026-12-23 and 2026-12-24 reviews cover upstream through 2026-12-21, 2026-12-23 and 2026-12-24 in [UPSTREAM_REVIEW_2026-12-22.md](UPSTREAM_REVIEW_2026-12-22.md), [UPSTREAM_REVIEW_2026-12-23.md](UPSTREAM_REVIEW_2026-12-23.md) and [UPSTREAM_REVIEW_2026-12-24.md](UPSTREAM_REVIEW_2026-12-24.md).
Working branch: main.

## Goals

- Make HanaCreate a standalone drawing application with its own document model, engine, renderer, package identity and release lifecycle.
- Preserve the existing ProCraft-inspired interaction model and professional drawing workflow. Replace engine ownership, not the human-facing UX wholesale.
- Use Rust and Zig as primary implementation languages with one clear owner for each domain.
- Use HanaVeronica as the storage/versioning foundation through a small adapter, not as a second drawing engine.
- Make .hanacreate the native, versioned project format.
- Keep upstream ProCraft compatibility as explicit import/export and selectively fetched reference commits. Do not continuously merge upstream application state.

## Current repository state and safety

- main is checked out and tracks origin/main.
- The post-rebase `main` worktree was clean at the 2026-12-29 review; there were no remaining stash entries. The branch contained 21 local commits beyond `origin/main`.
- The stylus SDK remains isolated in HanaCreate-stylus-sdk; it was not merged or modified.
- upstream points to https://github.com/artcraft-android/procraft.git. Its current fetched main is 75efef4b.
- HanaVeronica at ~/Projects/HanaVeronica declares MIT with `LICENSE-MIT` at workspace commit `1a6f2a8a40f9e9d1317e92011f1cf8e7ac3be1ff`. Its `hanacreate-format` and `hv-identity` crates are consumed as a vendored snapshot under `vendor/hanaveronica/`, pinned to that commit with `license = "MIT"` and the license file beside `PIN`. Do not add HanaVeronica as a public Git dependency or point Cargo at an absolute path into it.
- FigCraft is available at ~/Projects/GitReferences/figcraft. Use its crate-layer enforcement, command catalog, local xtask and reproducible CI approach as architectural references, not as a dependency.

## ProCraft investigation: evidence, not assumptions

### GPU residency

The upstream renderer's Canvas initializes resident_budget to zero, and its documented zero semantics are unlimited GPU residency. However, the Android initialization path is present:

- Android now samples currently available memory and configures the legacy CPU raster working set independently of document layer count.
- The same path sets the resident texture budget to memory.totalMem / 4.
- crates/core/src/layers.rs turns the device budget into a per-canvas budget after reserving working textures.
- crates/gpu/src/canvas.rs uses zero as the no-limit sentinel and otherwise parks layer textures and packs older undo history.

Conclusion: "Android never initializes a nonzero residency budget" is not supported by the inspected upstream source. The policy may still be too generous for a particular GPU, driver, canvas size or simultaneous workload. Measure peak process RSS, GPU allocation where exposed, resident/parked layer bytes, readback/upload volume, frame-time percentiles and OS memory-pressure events on the device under test before changing policy.

### GPU idle polling

crates/core/src/frame_loop.rs checks an outstanding submission at a 500-microsecond interval while it is not yet known to be complete. crates/core/src/render.rs delegates the check to Gpu::idle(). The loop otherwise sleeps on its wake primitive and has separate retry/backoff behavior for unavailable surfaces.

Conclusion: the interval is a benchmark candidate, not a confirmed frame-rate or battery bottleneck. Compare wakeups, idle checks, CPU time, energy/battery drain and input-to-present latency under controlled workloads. Prefer completion-driven wakeups if the backend/runtime provides a safe portable completion signal; otherwise use an adaptive bounded strategy rather than assuming a fixed interval is harmful.

### Device-specific GPU workarounds

PowerVR, Mali and Adreno paths are compatibility evidence. Replace vendor-name heuristics with capability checks wherever possible, retaining a quirk only when a reproducible device/driver test demonstrates that capability probing is insufficient. Every retained quirk needs a device/driver predicate, reason, regression fixture and removal condition.

## Upstream PRs and commits fetched for reference

tools/refresh-procraft-reference.sh refreshes the upstream remote and stores PR heads, selected commit objects and the latest upstream release tag under refs/hanacreate/procraft/*. It does not merge, cherry-pick or check out any upstream branch.

### Pull requests

| PR | State at inspection | Reusable lesson |
|---|---|---|
| [#431](https://github.com/artcraft-android/procraft/pull/431) | Merged as 5a0bdefe | Wet-brush/QuickShape latency: provisional lower-resolution rendering, stable source-image selection and avoiding expensive full-stroke rebuilds while dragging. Reimplement against HanaCreate's tile/operation model. |
| [#407](https://github.com/artcraft-android/procraft/pull/407) | Merged as bdd75cd4 | Deferred stamps must become visible as soon as the GPU actually renders them; preserve dirty-region and frame-budget correctness. |
| [#288](https://github.com/artcraft-android/procraft/pull/288) | Open at inspection | Pen-up must not synchronously flush a long stroke. The PR reports 105–245 ms on its stated desktop test; this is not Android benchmark evidence. |
| [#200](https://github.com/artcraft-android/procraft/pull/200) | Closed, not merged | Non-destructive adjustment layers are a useful document-graph feature. Rebuild the concept with typed adjustment nodes and explicit evaluation/cache semantics; do not import this patch wholesale. |
| [#99](https://github.com/artcraft-android/procraft/pull/99) | Closed, not merged | Keep a repeatable brush preview comparison harness with image outputs and error metrics. |
| [#142](https://github.com/artcraft-android/procraft/pull/142) | Open at inspection | Brush compatibility tests should cover actual stroke output, pressure, grain, wet controls and serialization round trips. |
| [#9](https://github.com/artcraft-android/procraft/pull/9) | Closed, not merged | Unknown brush-file fields should survive import/export losslessly even before the engine implements them. |
| [#116](https://github.com/artcraft-android/procraft/pull/116) | Open at inspection | Impasto needs a first-class height/material representation and GPU parity tests; do not bolt height onto a flat RGBA layer without defining its lifetime and compositing. |

### Selected upstream commits

| Commit | Subject | Use in rewrite |
|---|---|---|
| 9056e971a17b | Mali dual-brush memory and diagnostics | GPU allocation accounting, low-memory stress tests and diagnostics. |
| 8f1ff135d491 | Large layered PSD stroke regression tests | Keep large imported documents in performance regression coverage; this commit primarily adds tests. |
| 4cfee9ae0461 | Adreno compute-pass fallback correctness | Backend capability/fallback and shader parity cases. |
| d4574a8b603c | Avoid tablet redraw/heat while undo history is packed | Idle scheduling and background packing must not trigger unnecessary frames. |
| 11616c814a23 | Brush Studio settings stalls | Separate expensive brush preparation from UI state changes; test responsiveness while changing controls. |
| 20b8c11a90d0 | Wet drawing-pad memory limits | Bound temporary render resources as well as document layers. |
| 3da3d9b19b88 | Vector layer Adreno crash fix | Vector path rendering must be covered on constrained GLES/Adreno devices. |
| 56c07d474732 | Layer opacity interaction OOM fix | Interactive layer operations must share the same memory admission policy as rendering. |
| 4650cb76bd25 | Mali artwork-open crash and shader diagnostics | Device-loss recovery, backend fallback and actionable startup diagnostics. |

Use these as regression scenarios and design evidence. Cherry-pick only a self-contained fix if it is still needed during the migration; the goal is not to preserve ProCraft's internal architecture.

## References fetched after the 2026-12-03 move

`tools/refresh-procraft-reference.sh` now fetches from the canonical repository and records merged commits by SHA, PR heads and the latest release tag (`refs/hanacreate/procraft/tag/v0.0.9-beta-nightly.20261219.1`). PR heads 507, 515 and 520 no longer exist upstream; their merged commits are recorded instead.

| Reference | Subject | Use in the rewrite |
|---|---|---|
| `af54636` (#498) | A round tip softens its edge as a picture does | Brush tip antialiasing parity fixture. |
| `6fd8777` (#499) | Pen samples queue only while a stroke is open | Input batching rule for the session adapter. |
| `7ab3c57` (#500) | A lost GPU lowers the layer memory ceiling | Device-loss recovery in the residency policy. |
| `e6f7319` (#501) | Grid size spans the canvas longer side | Guide geometry reference case. |
| `23a31e5` (#507) | Save to Gallery from share sheets | Android share-intent edge cases. |
| `59f01d7` (#509) | Source Library shows recreated textures | Brush texture ownership and naming. |
| `2daf9fd` (#515) | Brush Studio pad keeps strokes through late samples | Interactive preview state, not document state. |
| `a3840c2` | Stroke look-ahead shares its history | Cost model for long strokes; regression target for our own stroke kernel. |
| `eb917c7` | Glaze parts copied on the GPU | Cross-backend pass parity. |
| `c70e7ca` | Backend retried once per build or driver | Backend selection evidence, and why the fallback must be reversible. |
| `54383b4`, `35a9b031` | Slow-frame and stroke logging | Diagnostics fields worth keeping, without the legacy engine. |
| `#525`, `#523`, `#473`, `#478` | Open upstream PRs | Read before designing canvas-edge paint retention, project undo, wet tips and QuickShape editing. |

## Upstream review 2026-12-22

Full review: [UPSTREAM_REVIEW_2026-12-22.md](UPSTREAM_REVIEW_2026-12-22.md).
The review covers 466 upstream commits from merge base `237022d2` to `2c47a2b6` (2026-11-24 to 2026-12-21).
It classifies every commit as BRING (11 clean cherry-picks), BACKPORT (46 manual candidates), REFERENCE (247), FEATURE (22), LATER (42) or SKIP (98).
The 11 clean cherry-picks target the current Android tablet and desktop path: `7414a95a`, `2042079a`, `26e9df72`, `982441e1`, `19fcecae`, `78781130`, `03eeb095`, `e6782548`, `c39a5b82`, `5783eec0`, `271ee586`.
The selected new references are pinned in `tools/refresh-procraft-reference.sh` under `refs/hanacreate/procraft/commit/<12>`, and the latest upstream tag `v0.0.9-beta-nightly.20261219.1` under `refs/hanacreate/procraft/tag/<tag>`.
`#523` merged as `b0b4bed2` with follow-ups `f205d78d` and `4cab384a`; `#525` merged as `27e836b6` and `9939c7f0`. `#473` and `#478` remain unmerged upstream.

## Upstream review 2026-12-23

Full review: [UPSTREAM_REVIEW_2026-12-23.md](UPSTREAM_REVIEW_2026-12-23.md).
The review covers 59 upstream commits from `2c47a2b6` to `5ba35393` (2026-12-21 to 2026-12-23).
It classifies every commit as BRING (3 clean cherry-picks), BACKPORT (26 manual candidates), REFERENCE (6), FEATURE (7), LATER (5) or SKIP (12).
The three clean cherry-picks are applied on main: `6de233ee` as `1953e31d`, `f23e695a` as `12e5b134` with canvas-wait fixes, and `1cc4f765` as `fab0535b` without key-held sizing.
The 42 selected commits are pinned in `tools/refresh-procraft-reference.sh` under `refs/hanacreate/procraft/commit/<12>`. The latest upstream tag remains `v0.0.9-beta-nightly.20261219.1`.

## Upstream review 2026-12-24

Full review: [UPSTREAM_REVIEW_2026-12-24.md](UPSTREAM_REVIEW_2026-12-24.md).
The review covers 98 upstream commits from `5ba35393` to `639301c3` (2026-12-23 to 2026-12-24).
It classifies every commit as BRING (2 clean cherry-picks), BACKPORT (51 manual candidates), REFERENCE (8), FEATURE (11), LATER (17) or SKIP (9).
The two clean cherry-picks are applied on main: `4bf7b6b5` as `56e533e6` (desktop save, export and share overwrite protection) and `44921592` as `125f82de` (large package ZIP and PSD size error).
The 72 selected commits are pinned in `tools/refresh-procraft-reference.sh` under `refs/hanacreate/procraft/commit/<12>`. The earlier extra pin `639301c35efa` remains in the script. The latest upstream tag remains `v0.0.9-beta-nightly.20261219.1`.

## HanaVeronica integration boundary

HanaVeronica already contains useful storage primitives:

- hv-identity: SHA-256 archive identity and streaming hash state.
- hv-format: the existing HVS container/archive implementation. Its container reader uses Unix-only file APIs and its writer buffers plaintext objects; it is not the native HanaCreate package backend.
- hv-store, hv-state and hv-repository: immutable object/pack storage and repository state, but their own architecture document still marks transaction coordination, generation publication and parts of read-side verification as unfinished.
- Zig independently verifies published byte contracts; Python is an offline fixture/oracle tool.

The native package implementation lives in HanaVeronica at crates/hanacreate-format. It is a separate HNCREAT1 format, not a wrapper around HVS. It uses hv-identity for SHA-256 object identity and Zstandard for optional compression. The current crate is portable at the Rust source level and has no Unix file-descriptor dependency.

HanaVeronica stays the development home for that crate. HanaCreate consumes a byte-exact snapshot in `vendor/hanaveronica/` with `PIN` recording the source commit and one SHA-256 per file. `tools/sync-hanaveronica.sh` refreshes the snapshot and `--check` fails the build on drift, so nothing is developed or edited in the vendored copy.

The HNCREAT1 package writer now streams one object at a time from an `ObjectSource` into the output package; the older `PackageBuilder` still buffers its object set and compressed output in memory. HanaCreate's `hanacreate-storage` layer supplies the pieces the envelope leaves out: a manifest schema, multi-generation snapshots, atomic publication, history pruning, object reuse, a SQLite working store with incremental object streaming, and an edit journal with pending-edit replay and recovery reports. Content-defined chunking, Android device qualification and broader large-canvas testing remain open. Reader limits are format safety limits, not a device-specific memory policy. HanaVeronica is MIT-licensed; refresh `vendor/hanaveronica/` and `PIN` from a clean checkout with `tools/sync-hanaveronica.sh` so the snapshot names the current commit. No absolute home-directory path may enter Cargo.toml.

Keep hv-format, HVS-Archive, hv-store and hv-repository out of the native document path for now. They remain HanaVeronica's legacy/storage research projects. Qualify their transaction and recovery behavior independently before considering them for version-history storage. The native .hanacreate envelope must not inherit HVS archive naming, BLAKE2b object IDs, XZ compatibility, Unix file APIs or repository transaction assumptions.

Do not put source crates under Cargo's target/ directory. Cargo owns it as disposable build output and cargo clean removes it. Use a stable workspace crate/vendor location. The HanaVeronica workspace is now MIT-licensed and committed; `tools/sync-hanaveronica.sh` refuses to pin a dirty checkout, so commit there before refreshing the snapshot.

## Native .hanacreate document model

### Document and canvas

- Stable document, layer and object IDs.
- Logical canvas extent independent of device pixels: width/height, aspect ratio, unit (px, mm, cm, inch), DPI and colour profile.
- Presets such as 16:9 and 4:3 are conveniences; exact dimensions such as 1920x1080 remain first-class.
- The new document model has no inherited 16,384-pixel edge clamp. A 32,768 × 24,576 canvas is covered by a unit test. The legacy ProCraft Document still clamps to 16,384, and its CLIP/PSD import adapters reject larger edges. Those restrictions remain in the old path until the tiled renderer and new import adapters can open, edit, save and export such documents without allocating a full-canvas texture.
- Scaleable is a capability/semantic tag, not a promise that every pixel operation is mathematically reversible.

### Layer model

A new Standard layer is its own first-class Standard Paint type, distinct from Hybrid and Raster:

1. Retained source operations: typed brush programs, pressure-aware strokes, fills, transforms and deterministic parameters.
2. Raster tile checkpoints: disposable render caches that accelerate open and redraw; they never replace retained source operations.
3. Explicit pixel-native operations: smudge/wet mixing, liquify and filters, each represented by a deterministic simulation or a declared rasterization boundary.
4. An explicit rasterization boundary only when an operation cannot be replayed at another resolution. Preserve the pre-boundary source and record the resulting pixel-native checkpoint; never silently discard source geometry.

Pure vector layers remain vector. Pure raster layers remain supported. Hybrid remains a separate representation for content that deliberately combines independently managed raster and vector payloads. Blend modes belong to the layer compositor, not to any one storage representation.

### Rendering and memory

- CPU-side document data and operation history are authoritative; GPU textures are bounded, disposable caches.
- Use sparse fixed-size tiles, dirty rectangles and mip/LOD levels. Tile dimensions and pixel formats must be selected by benchmarks, not assumed from ProCraft.
- Separate budgets for decoded CPU tiles, GPU-resident tiles, transient stroke/work textures, undo checkpoints and export buffers.
- Zero must never mean unlimited residency in the new engine. An absent budget means derive a conservative device profile; explicit unlimited mode, if ever supported, must be opt-in and visibly bounded by device capability.
- Schedule visible tiles and active edits first, then nearby prefetch. Cancel stale work by generation/version so older jobs cannot overwrite newer edits.
- Composite only dirty regions. Never require a full-canvas readback for ordinary painting or saving.
- Every blend mode has a deterministic CPU oracle and GPU implementation with cross-backend golden tests.

### Storage size and versioning

- Store sparse tile payloads and retained operation chunks as immutable content-addressed objects.
- Omit fully transparent/zero tiles; deduplicate identical objects and reuse unchanged chunks between save generations.
- Use Zstandard with a measured device profile. HanaVeronica's current format benchmark found 8 KiB-average chunking larger/slower than whole-file compression on its samples; a 256 KiB average was near whole-file size with fewer objects. Treat 256 KiB as a benchmark starting point, not a universal constant.
- Keep previews/thumbnails reproducible and regenerable; never store full-resolution duplicate previews when a small LOD suffices.
- Save atomically as immutable snapshots with parent snapshot IDs and a journal/commit record. A failed save must leave the last committed snapshot readable.
- Keep document undo/redo separate from durable version history. Version history stores snapshots/deltas; undo stores editing transactions.
- Unknown optional records round-trip unchanged; unknown required features fail with a clear compatibility error.

## Runtime ownership

| Area | Owner |
|---|---|
| Document graph, layer semantics, operation log and undo/redo | HanaCreate Rust document/engine crates |
| Brush model, stroke sampling and CPU blend oracle | To be moved from legacy engine into HanaCreate-owned Rust crates |
| GPU tile cache, command scheduling, WGSL pipelines and backend adapters | HanaCreate hanacreate-renderer, wgpu initially |
| Optional hot kernels / independent verifier for stable binary contracts | Zig, only where profiling or independent verification justifies it |
| Android lifecycle, input dispatch, permissions, Compose presentation | Kotlin adapter |
| Desktop windowing and input | Thin desktop adapter |
| Storage framing, object IDs, compression and verified object access | HanaVeronica through hanacreate-storage |
| Product UX and HCI | Preserve the current ProCraft-inspired interaction design while replacing its backend contracts |

Do not route every pointer sample through Rust/Zig FFI. Batch input and GPU work; keep the UI thread limited to interaction state and dispatch.

## Standalone repository and upstream policy

- HanaCreate owns its product name, package IDs, native file format, release versions, issue tracking and CI.
- ProCraft is a compatibility/reference source, not a parent branch.
- Keep the upstream remote read-only for source archaeology. Fetch PR heads/commits into refs/hanacreate/procraft/*; never merge upstream main as a routine update.
- Port behavior with HanaCreate types and tests. Record upstream PR/commit provenance and license notices for any code actually reused.
- Retain import/export adapters for ProCraft/Procreate/PSD/CLIP as separate modules. File-format limitations must be reported per feature; they must not dictate the native document model or impose arbitrary fixed canvas limits.

## CI and delivery model

Follow FigCraft's useful pattern: a local, deterministic cargo xtask ci (or equivalent script) is the authoritative entry point. It should run formatting, workspace checks, unit/property/fuzz tests, serialization golden tests, CPU/GPU parity, ABI smoke tests, Android cross-builds and benchmark smoke checks. GitHub Actions can mirror this command, but local reproducibility and self-hosted runners remain first-class.

Add crate dependency-layer checks so UI/platform adapters cannot leak into the document or renderer domain. Keep benchmark artifacts and device qualification logs alongside release evidence.

## Implementation sequence

1. Foundation qualification: the HanaVeronica API and MIT licence are settled; refresh the vendored snapshot, then qualify the HNCREAT1 writer/reader together with HanaCreate's atomic publication, history and recovery path.
2. Document kernel: create HanaCreate-owned document/layer IDs, canvas units, stable graph, hybrid layer representation and deterministic serialization tests. [Initial model crate implemented.]
3. Editing engine: move document mutations, transactions and undo/redo behind hanacreate-engine. [Initial transaction/session slice implemented.]
4. Tile renderer: build bounded CPU/GPU tile pools, a CPU compositor and blend-mode oracle; then GPU implementation and parity fixtures. [Nonzero budgets and priority admission policy implemented.]
5. Standard Paint layer: retained typed brush programs/strokes, tile checkpoints, deterministic pixel-native operations and explicit rasterization boundaries. Keep Hybrid as a separate layer type.
6. Memory scheduler: device-derived budgets, visible/active tile priorities, stale-job cancellation, memory-pressure handling and no-unbounded default.
7. UI adapter: keep current interaction design; replace ProCraft core calls behind a narrow HanaCreate session API.
8. Compatibility: import/export ProCraft projects, PSD and CLIP through adapters; round-trip unknown metadata and report unsupported effects.
9. Version history: atomic snapshots, content reuse, recovery, local version browser and deterministic diff/restore.
10. Retire legacy engine: remove ProCraft engine crates and compatibility-only logic only after feature parity, import coverage, save/reopen, undo/redo and device performance gates pass.
11. Standalone release: own package identity, local CI/CD, release signing, changelog and support channels.

## Acceptance gates

- A clean clone builds without references to a developer's home directory.
- A 16:9, 4:3, physical-unit and exact-pixel canvas round-trips without dimension drift.
- Standard Paint layers scale up/down without losing retained brush/stroke source; raster-only operations are clearly marked and remain pixel-faithful. Hybrid remains a separate layer representation.
- All layer blend modes pass CPU golden vectors and GPU parity tests on Vulkan and GLES; unsupported paths fail safely.
- Large layered projects open, paint, save, reopen, undo and export without unbounded GPU residency or full-canvas readback.
- Save interruption preserves the previous committed snapshot; recovery and version restore are tested.
- Storage benchmarks report bytes, encode/decode time, peak memory and reuse across successive versions on desktop and the device under test.
- No ProCraft-only fixed canvas/PSD/CLIP limit survives unless a documented external format or hardware constraint requires it.
- Every performance claim includes repeatable workloads, device/driver identity, p50/p95 frame/input latency, CPU wakeups, peak memory and battery/energy measurements where available.
