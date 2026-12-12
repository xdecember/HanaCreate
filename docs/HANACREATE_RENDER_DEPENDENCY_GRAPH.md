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

## Scheduling and high-DPI quality

The scheduler first enforces hard classes: active edit, visible, prefetch, then background. Within a
class, the next version should score work by its frame deadline, distance from the stylus, visible
area, density gap, expected render cost, memory cost, and likely reuse. A cheap tile near the stylus
can beat an expensive tile at the far edge of the viewport. A tile that misses its deadline must not
block input or cause an edit to fail.

Zoom changes the required pixel density. It does not lower the detail of the artwork. Before a
zoom-in transform becomes visible, the renderer must prepare the target-density tiles for the new
viewport. It must not fill the gap with a lower-density preview. If the target tiles are not ready,
keep the last fully resolved view while the renderer prepares them. Continue collecting stylus input
in the independent input queue. Give the stylus tile and its immediate neighbors the first render
deadline. Lower-density tiles are allowed for thumbnails and offscreen navigation caches. They are
not a substitute for focused canvas detail or an export source. A cache miss renders from the
retained document data at the requested density. Zooming out can reuse higher-density tiles and
filter them for display.

## Known limits / next steps

1. Dependency lookup and a cache-miss render currently decode the operation payloads separately.
   A session-owned index should decode each immutable stroke once per document revision and retain
   only its content ID and conservative bounds.
2. The CPU renderer now rasterizes only strokes whose bounds intersect the requested tile, but it
   still scans and decodes the operation stream to find those candidates. The same spatial index
   should feed dependency lookup and rendering so off-tile payloads are not decoded per tile.
3. The current native session renders the first Standard Paint layer in isolation. A production
   compositor must add group, layer, mask, blend, color-transform, and child-tile dependencies
   before its output can replace the application canvas.
4. Pixel-native operations need explicit footprints or a declared full-layer dependency. Until then,
   conservative invalidation is intentional.
5. The scheduler has priority classes and density-aware work. It does not yet use a measured cost
   model or frame-deadline feedback. Add those inputs without weakening the high-DPI display rule.

## Required regression

`tile_cache_keeps_unaffected_tiles_when_a_distant_stroke_is_added` proves that a distant stroke
preserves the same cached `Arc`, while the tile it intersects is rerendered and its pixels change.
`tile_dependency_bounds_cover_rotated_square_stamps` guards the conservative bounds for rotated
square stamps.
