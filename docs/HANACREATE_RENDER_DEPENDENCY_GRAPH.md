# HanaCreate render dependency graph

## Goal

A rendered tile is a derived value of the immutable document objects that can affect its pixels.
A document-wide revision is too broad: changing a distant stroke, a title, or an unrelated layer
must not force every visible tile to render again.

## Current contract

`hanacreate-renderer::standard_paint_tile_dependency` computes a deterministic SHA-256 fingerprint
for one Standard Paint tile. The fingerprint includes the tile geometry and the ordered content IDs
of procedural strokes whose conservative transformed bounds intersect the tile. The bounds use
all retained sample positions, the transform's row extents, the maximum procedural diameter
factor, and one output-pixel antialias margin. Circle and square stamps use their respective
transformed extents.

The session cache key combines that fingerprint with the layer identity and exact tile geometry.
It no longer uses the document revision. A tile therefore remains reusable when an edit cannot
change its pixels, while a changed, inserted, removed, or reordered intersecting stroke changes the
fingerprint. Content IDs make the dependency immutable and naturally compatible with Rust-owned
`Arc` snapshots and the content-addressed object store.

Pixel-native effects do not yet carry spatial footprints. They conservatively participate in the
whole ordered operation dependency. Their renderer remains a separate fidelity boundary and does
not silently treat a preview cache entry as authoritative painting data.

## Ownership and lifetime

- The document and immutable payload objects own authoritative painting data.
- The renderer derives dependency fingerprints and pixel tiles from immutable snapshots.
- The session owns the bounded decoded-tile cache. Eviction drops only derived `Arc<[u8]>` buffers.
- A cache miss always renders from the retained document snapshot; admission failure never rejects
  a painting transaction.

Rust ownership is explicit: a render snapshot keeps its `Arc`-backed objects alive for the render,
while cache eviction only removes the cache's own strong reference. No collector or cache callback
owns document lifetime.

## Known limits / next steps

1. Dependency lookup and a cache-miss render currently decode the operation payloads separately.
   A session-owned index should decode each immutable stroke once per document revision and retain
   only its content ID and conservative bounds.
2. The CPU renderer now rasterizes only strokes whose bounds intersect the requested tile, but it
   still scans and decodes the operation stream to find those candidates. The same spatial index
   should feed dependency lookup and rendering so off-tile payloads are not decoded per tile.
3. The current native session renders the first Standard Paint layer in isolation. A production
   compositor must add group/layer/mask/blend dependencies, color transforms, and child tile
   dependencies before its output can replace the application canvas.
4. Pixel-native operations need explicit footprints or a declared full-layer dependency. Until then,
   conservative invalidation is intentional.
5. Density/LOD is a sampling choice, not permission to lower final detail. Visible tiles must refine
   to the density required by the current zoom; the stylus focus gets scheduling priority without
   reducing the final-resolution source or export quality.

## Required regression

`tile_cache_keeps_unaffected_tiles_when_a_distant_stroke_is_added` proves that a distant stroke
preserves the same cached `Arc`, while the tile it intersects is rerendered and its pixels change.
`tile_dependency_bounds_cover_rotated_square_stamps` guards the conservative bounds for rotated
square stamps.
