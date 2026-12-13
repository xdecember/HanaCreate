# .hanacreate package format

Status: HNCREAT1 envelope implemented in HanaVeronica on 2026-12-01 and consumed by `crates/hanacreate-storage` through a pinned snapshot. `crates/hanacreate-bridge` maps layer pixels to and from the document, and the desktop app saves and opens `.hanacreate` files through it. Masks and clipped layers are kept. Filter layers and plugin layers are refused rather than dropped.

## Ownership

- hanacreate-document in HanaCreate owns document meaning: canvas extent, layer graph, blend modes, retained operations, rasterization boundaries, color profile and compatibility features.
- hanacreate-format in HanaVeronica owns package framing, object identity, compression and verified object reads.
- HanaCreate owns the storage adapter, save generations, snapshot history and recovery policy.
- hv-format and HVS-Archive remain legacy HanaVeronica formats. The native .hanacreate path does not use their file format or Unix-specific implementation.

## HNCREAT1 envelope

The package begins with an 88-byte little-endian header:

| Field | Bytes | Meaning |
|---|---:|---|
| Magic | 8 | HNCREAT1 |
| Version | 2 | 1 |
| Flags | 2 | Must be zero |
| Manifest length | 8 | UTF-8 JSON manifest byte length, bounded by reader limits |
| Index offset | 8 | Absolute offset of object index |
| Index length | 8 | Exactly object count × 64 |
| Data offset | 8 | First object payload |
| Object count | 8 | Number of unique content objects |
| Manifest digest | 32 | SHA-256 of exact manifest bytes |
| Reserved | 4 | Must be zero |

The manifest starts at byte 88. The index follows the manifest. Index records are sorted by SHA-256 object ID and contain a 32-byte digest, 64-bit absolute payload offset, 64-bit stored length, 64-bit plain length, one codec byte and seven reserved zero bytes. Payloads follow the index without gaps or trailing unindexed data.

Codec 0 stores bytes unchanged. Codec 1 stores a Zstandard frame. The writer chooses compressed storage only when it is smaller. Readers verify the uncompressed length and SHA-256 digest before returning an object. Duplicate object content is stored once.

Default reader limits are 64 MiB for the manifest, 1 GiB per object and one million objects. Applications should pass stricter limits based on their platform and available memory.

## Manifest and generations

One package holds every saved generation of one artwork. The manifest is HanaCreate JSON, not HanaVeronica's concern:

```json
{
  "format_version": 3,
  "current": 1,
  "dependencies": {
    "content_objects": [],
    "color_profiles": [],
    "brush_programs": []
  },
  "snapshots": [
    { "id": 0, "parent": null, "revision": 1, "saved_at_unix_ms": 0, "label": null, "document": { } },
    { "id": 1, "parent": 0, "revision": 2, "saved_at_unix_ms": 0, "label": null, "document": { } }
  ]
}
```

A snapshot stores the logical document graph only. Tiles, retained operations, brush references, ICC profiles and previews are content objects referenced by ID, so two generations that share a tile store it once. Snapshot IDs are sequential from zero, a parent is always older than its child, and `current` points at the snapshot to open. Dropping a generation renumbers the survivors, so the oldest survivor has no parent and each later one's parent is the snapshot before it.

Manifest format 2 adds layer masks and clipping. Format 3 adds a dependency inventory of referenced content objects, embedded ICC profiles, and procedural brush payload IDs with brush identity and version. Versions 1 and 2 still open; missing dependency inventories default to empty and the next save normalizes the manifest to format 3. The inventory is a manifest of resources already referenced by the document, not a substitute for typed references to external grain textures, fonts, linked images or plugin assets.

The rules `hanacreate-storage` enforces:

- Object identity is SHA-256. A document content ID of any other digest algorithm is rejected, not converted.
- Object bytes are verified against their content ID before they enter a package.
- A document revision cannot go backwards relative to the newest snapshot.
- A save is written to a temporary file beside the target, flushed, synced and renamed, so an interrupted save leaves the previous package readable.
- With `reuse_existing`, unchanged objects are copied forward from the previous package instead of being requested again, and the resulting save reports objects written, objects reused, generations dropped, plain bytes and package bytes.
- `HistoryPolicy` bounds a package. A save keeps the newest `keep_recent` generations plus every labeled one, renumbers the survivors and leaves out the objects only dropped generations referenced. The default keeps every generation.

Tile maps serialize as an ordered entry list because JSON cannot key a map by a struct coordinate.

## Layer pixels

`crates/hanacreate-bridge` is the only place that converts between the app's flat layer stack and the document's layer tree, so a save and its reopen agree on every detail:

- A paint layer is `Rgba8Linear` raster content tiled at 256 pixels a side, straight (not premultiplied) RGBA8. Edge tiles are stored at their real size, and a fully transparent tile is omitted rather than stored.
- A group is a group layer whose children keep their order, bottom first.
- Names, visibility, blend mode and opacity survive. Opacity is stored in basis points, so it is exact to 0.01%.
- A layer mask is straight RGBA8 raster content of its own, kept beside the layer with its own visibility. The compositor reads its brightness as coverage.
- A clipped layer keeps its clip flag and its position over the layer it clips to.
- Filter layers and plugin layers change how an artwork looks and the document model has no place for them yet. A save refuses such an artwork with a message instead of writing it without them.
- A layer's editable text, alpha lock, lock, private flag and drawing assist are not kept: their pixels are.

The `hanacreate-bridge` adapter still reads each legacy layer into full-canvas pixels before it hands tiles to storage, so saving a large multi-layer canvas costs its plain pixel size in memory. `hanacreate-storage` and the SQLite working store can take objects from a streaming source (`StreamObjectSource`, incremental BLOB I/O); the bridge does not use that path yet.

## Vendored dependency

`crates/hanacreate-format` and `crates/hv-identity` are copied byte for byte into `vendor/hanaveronica/` from the HanaVeronica workspace, which remains their development home. `PIN` records the source commit and one SHA-256 per copied file. `tools/sync-hanaveronica.sh` refreshes the snapshot and `--check` fails on drift. Nothing is edited in the vendored copy.

## Document model

The manifest references content objects. It must not embed large raster payloads as base64 or duplicate the same content under multiple names. Tile payloads, retained vector operations, brush/material resources and derived previews are separate objects. Transparent tiles are omitted by the document layer, not by the container.

A Standard layer is a distinct Standard Paint content type, not Hybrid. Retained procedural brush programs, samples, vector-capable operations and deterministic parameters are authoritative; raster tiles are disposable checkpoints. Pixel-only operations such as wet mixing, smudge and liquify use explicit deterministic simulation or create declared rasterization boundaries while preserving earlier source operations. Hybrid remains a separate representation for deliberately mixed raster/vector payloads.

Canvas extent is stored in logical units and rational values. Presets such as 16:9 and 4:3 are labels; exact pixel dimensions and physical dimensions at a declared DPI remain first-class. Scaleable describes the retained source content, not a false guarantee that pixel operations can be inverted without loss.

## Current implementation limits

The vendored `hanacreate-format` envelope writer is portable Rust with round-trip, deduplication, corruption and trailing-data tests. Its builder still buffers the object set and the compressed output in memory, and it has no content-defined sub-object chunking, encryption or signature policy.

Those writer limits do not apply to every part of the save path. `crates/hanacreate-storage` implements the HanaCreate side that the envelope does not: multi-generation manifests, atomic publication through a temporary file plus flush, sync and rename, `reuse_existing` object carry-forward, `HistoryPolicy` pruning, and a SQLite working store with incremental object streaming, revision summaries, labels, restore-as-new-revision and storage accounting. Recovery journals and qualification on large real canvases remain open. HNCREAT1 is now the desktop and native Android save format; do not treat the remaining writer limits as an unimplemented storage layer.

The HanaVeronica workspace declares MIT (workspace commit `3410455a1837223f4ca339e43b4754d57549713b`). `vendor/hanaveronica/` is pinned to that commit, its manifest carries `license = "MIT"`, and `LICENSE-MIT` sits beside `PIN`. The sync writes the source workspace license into the vendored manifest and copies the license files, so a refresh cannot leave a stale license behind. `sha2` stays at `=0.10.9` because the copied crates and HanaCreate's own crates use that version. Run `tools/sync-hanaveronica.sh` from a clean HanaVeronica checkout to refresh the snapshot and PIN, then `tools/sync-hanaveronica.sh --check` to confirm. HanaCreate must not depend on an absolute path into HanaVeronica; the vendored snapshot keeps clean-clone builds reproducible and the ownership boundary explicit.
