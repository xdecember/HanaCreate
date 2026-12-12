# Progressive import with source preservation

Import is a conversion workflow, not a one-shot decode that either succeeds completely or drops
unsupported content.

## Current implementation status

PSD import has a bounded-memory regression test for 113 full-canvas layers. PDF import creates
file-backed layers, and the Android PDF rasterizer renders each page through a 128-row bitmap strip
and a streamed PNG encoder. The native PDF import test covers 1,001 pages. It does not exercise the
Android `PdfRenderer` strip encoder on a device or emulator.

The original-source object, per-layer retry state, and source-backed unsupported-layer nodes in
this document are target behavior. They are not yet connected end to end to the Android and iOS
import flows. Do not report an unsupported layer as preserved until the original bytes and its
metadata are committed and can be reopened.

## Retained source record

The target import record retains a content-addressed reference to the original source bytes
(subject to an explicit user setting to discard them). Each source layer records its stable source ID
and order, hierarchy, name, visibility, opacity, blend mode, transform, clipping and mask
relationships, text and effect metadata, color profile, and decoder/schema version. Preserve unknown
fields and binary chunks as opaque source data. Do not drop them because the current decoder does not
understand them.

## Per-layer conversion state

A source layer has an explicit state:

- `Discovered`: metadata parsed; no pixels decoded yet.
- `PreviewReady`: bounded preview available for navigation and layer selection.
- `Converting`: a cancellable, retryable conversion job is running.
- `NativeReady`: converted objects and fidelity metadata are committed.
- `UnsupportedPreserved`: original source and metadata are retained; no silent deletion.
- `FailedRetryable`: failure reason and decoder version are retained for retry.

The UI can show the source preview while native conversion is pending. Unsupported layers remain
visible as preserved source-backed nodes with a clear capability/fidelity state. A later decoder can
retry conversion without asking the user to locate the original file again.

## Conversion protocol

1. Store and verify the original source object before creating references to it.
2. Parse document/layer metadata incrementally; do not allocate every decoded layer at once.
3. Generate bounded previews and persist source-layer descriptors.
4. Convert layers independently into immutable native objects and commit each result idempotently.
5. Preserve unsupported operations and original layer payloads as source-backed nodes.
6. Mark the document import complete only when every source layer is either `NativeReady`,
   `UnsupportedPreserved`, or explicitly skipped by the user.
7. Report fidelity losses by layer and operation; never imply that an unsupported layer was imported
   faithfully just because a thumbnail exists.

Estimate each layer from its compressed bytes, decoded tile footprint, effect radius, and
conversion cost. Use the estimate to choose bounded concurrency and warn about expensive work. Do
not use it as an arbitrary layer-count, file-size, or physical-RAM rejection threshold. Conversion
uses bounded queues and yields to interactive work. Cancellation leaves a recoverable import
checkpoint and does not corrupt already committed objects.

## Retry and migration

A conversion result is keyed by source hash, source-layer ID, importer version and conversion options.
Repeating the same conversion is idempotent. A new importer version can produce a new native result
while retaining the original source and previous result until the user accepts the replacement.

## Required tests

- Import with one unsupported layer preserves its source bytes, order and metadata.
- Retry after a decoder upgrade converts that layer without reimporting the file.
- Cancellation and process death resume from the last verified layer checkpoint.
- Corrupt source hashes fail explicitly and do not produce a false `NativeReady` state.
- PSD/CLIP/PDF fixtures with large dimensions stay within bounded decode buffers and preserve
  metadata, ordering, visibility, blend and color-profile information.
