# Native Runtime Reliability Phase

This phase adds five reliability capabilities around the native painting runtime. It is deliberately
not a claim that the native renderer is already the application's primary canvas.

## Implemented foundations

### 1. Stroke provenance

The renderer diagnostic explain_standard_paint_tile returns the tile dependency fingerprint and the
ordered operations that contribute to that tile. Procedural-stroke records include operation index,
content payload ID, brush ID/version, deterministic seed and retained sample count. Pixel-native
operations are reported as opaque checkpoint dependencies rather than being misrepresented as
spatially understood.

This is a diagnostic API. It decodes stroke payloads and must not be called from the interactive
render hot path. It is not yet surfaced in a visual debugging UI or the platform bridge.

### 2. Sequenced stylus input

The document actor now supports explicit per-stroke sample sequence numbers. The initial sample
submitted with begin_stroke is sequence 0; later batches declare their first sequence. The actor
rejects gaps, duplicates and reordered batches, retains the rejected command at the queue head, and
does not advance its sequence watermark until sample count and timestamp validation succeed.

The UniFFI bridge exposes append_sequenced_samples; Android's HanaSession now submits sequence
watermarks and advances its local sequence only for samples accepted by the bridge. The legacy
unsequenced method remains for compatibility. The sequence protocol is not yet the input path for
the primary legacy canvas, and no device-level Pencil/stylus runtime test has been run in this phase.

A semantic rejection deliberately blocks later commands until the platform handles the error and
calls discard_rejected_input. It must not silently skip a sequence gap.

### 3. Artwork dependency manifest

.hanacreate manifest format 3 records:
- every referenced content object ID across retained snapshots;
- embedded ICC profile IDs;
- procedural brush payload IDs, brush IDs and brush versions.

Format 1 and 2 manifests remain readable; their missing dependency inventory defaults to empty and
is rebuilt on the next save. Package saving resolves brush payloads from the existing package first,
then the supplied object source, and fails instead of writing an incomplete brush inventory.

This is not yet a complete external-asset closure. The current document brush model does not expose
all possible grain textures, fonts, linked images, simulation implementations or plugin resources
as typed dependencies. The native SQLite revision store also does not yet persist this format-3
package manifest. Those require explicit domain references, not guessed filenames or IDs.

### 4. Predictive exact-density tile planning

plan_predictive_tile_demands combines viewport demands with caller-supplied predicted stylus
trajectory points. Current visible tiles retain the zoom-required density; predicted tiles outside
the viewport are queued as Prefetch at that same zoom-required density. The active tile retains its
higher density. TileScheduler::enqueue_predictive_demand validates that the render key exactly
matches the planned coordinate and density.

The planner does not downsample a predicted tile. However, this is not yet connected to live
stylus-velocity prediction, the Android/iOS canvas presentation loop, or a native compositor that
holds the previous resolved frame until exact-density tiles are ready. The strict high-DPI
presentation invariant therefore remains unproven at application runtime.

### 5. Adaptive checkpoint placement

Inspection of hanacreate-engine HistoryEntry, DocumentSession::undo and redo shows that undo
uses forward/inverse transactions; it does not replay the complete document operation log. Adding
full-document snapshots to each undo step would duplicate retained state and amplify Arc copy-on-write
cost without an established replay bottleneck.

For that reason, the adaptive policy is applied to expensive tile render replay, where checkpoints
already exist in the Standard Paint model. AdaptiveCheckpointPolicy makes a deterministic decision
from measured replay time, operations since the last checkpoint, estimated checkpoint bytes,
available checkpoint budget and memory pressure. Critical pressure defers checkpoint allocation.

The policy is currently a tested decision function, not yet wired to the renderer's checkpoint
writer or SQLite object lifecycle. Its default thresholds (24 operations / 8 ms) are starting values,
not empirically tuned values. Do not describe it as adaptive undo snapshotting.

## Evidence from this phase

Focused automated tests added and run:
- sequenced input rejects a gap and accepts the corrected next sequence;
- tile provenance reports the correct brush ID, brush version, deterministic seed and sample count;
- predictive planning emits a prefetch demand ahead of the stylus at zoom-required density;
- adaptive checkpoint decisions account for replay cost, memory budget and critical pressure;
- format-3 package manifests record brush/profile/content dependencies and format-2 JSON still
  deserializes with an empty dependency inventory.

The first focused engine test required compiling the wgpu dependency graph and exceeded the command
window once; a subsequent incremental run passed. The focused renderer and storage tests passed.
The host cargo check -p procraft-core --lib completed successfully, including the UniFFI bridge
API. A full procraft-core lib-test build was SIGKILLed under memory pressure when Cargo compiled
the library and test target concurrently. A single-job lib-only test build exceeded the available
verification window and was stopped; the bridge unit test remains unverified. Android Kotlin/NDK
integration still needs a clean verification run. No end-to-end Android/iOS native-canvas proof is
claimed.

## Remaining acceptance work

1. Wire live stylus velocity samples into the predictive planner and native tile queue.
2. Connect exact-density tile readiness to canvas presentation; never present a lower-resolution
   substitute beneath the active stylus at high zoom.
3. Expose tile provenance to a developer diagnostics surface with invalidation reasons and
   backend comparison.
4. Extend the dependency model for grain/image/font/simulation/plugin resources, then persist the
   same dependency closure in SQLite and .hanacreate.
5. Connect checkpoint decisions to real tile checkpoint creation, content-addressed storage and
   eviction; measure replay and memory before changing policy defaults.
6. Verify the UniFFI-generated Kotlin binding, Android ARM64 build and the complete sample
   sequence → transaction → save → terminate → reopen chain.
7. Keep the primary legacy renderer migration as P0: native preview/sidecar work is not equivalent
   to native primary-canvas painting.
