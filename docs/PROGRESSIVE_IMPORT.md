# Progressive import with source preservation

Import is a conversion workflow, not a one-shot decode that either succeeds completely or drops
unsupported content.

## Retained source record

Each imported document retains a content-addressed reference to the original source bytes (subject
to an explicit user setting to discard them). Each source layer records its stable source ID and
order, hierarchy, name, visibility, opacity, blend mode, transform, clipping/mask relationships,
text/effect metadata, color profile, and decoder/schema version.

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

Resource estimates guide scheduling and warnings; they are not arbitrary layer-count, file-size, or
physical-RAM rejection thresholds. Conversion uses bounded queues and yields to interactive work.
Cancellation leaves a recoverable import checkpoint and does not corrupt already committed objects.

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
