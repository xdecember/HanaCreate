# Paint operation fidelity contracts

A Standard Paint Layer is a compositing and editing model, not a promise that every operation is
infinitely resolution-independent. Fidelity belongs to each operation and to the dependency closure
needed to reproduce it.

## Contract dimensions

Do not model fidelity as one exclusive enum. An operation declares these independent properties:

| Dimension | Required declaration | Why it matters |
| --- | --- | --- |
| Reconstruction source | procedural, geometric, deterministic replay, or retained pixels | Identifies what is authoritative. |
| Resolution behavior | scale-independent, resolution-bound, or pixel-native | States what survives a new output size. |
| Determinism | canonical CPU result, backend-tolerant result, or explicitly nondeterministic | Makes cross-device expectations honest. |
| Spatial footprint | finite bounds, tile-local dependency, or full-layer dependency | Drives correct invalidation. |
| Version closure | operation schema, brush program, evaluator, simulation and color semantics versions | Prevents replay from silently changing over time. |

These dimensions can coexist. A procedural brush can still be pixel-native if it samples a fixed
texture. A replayable operation can be deterministic only when its random seed, brush program,
evaluator version, coordinate rules and color space are retained. A geometric path can contain a
raster-only texture dependency.

## Canonical operation record

Every accepted operation should retain:

- Stable operation ID and schema version.
- Reconstruction source and resolution behavior.
- Brush/program identity and immutable version, parameters and random seed where applicable.
- Canonical input samples, transforms, pressure/tilt curves and coordinate units.
- Color space, alpha convention, blend/composite semantics and relevant simulation version.
- Conservative spatial footprint and the dependency IDs used to compute it.
- Fidelity grade and any native-resolution ceiling for pixel-native inputs.
- Optional checkpoint object ID, without replacing the operation history unless the checkpoint is
  explicitly declared authoritative for that range.

The CPU reference evaluator defines canonical behavior. WGSL/GPU implementations are compared
against it with a declared numeric tolerance. A GPU result must not become the only surviving source
of truth for an operation that claims deterministic replay.

## Fidelity grades and export reporting

Report fidelity as a result, not a layer-type marketing label:

- **Exact reconstruction:** same source data and semantics are available at the requested output.
- **Deterministic reconstruction:** output is reproducible under the declared canonical evaluator,
  possibly with a documented backend tolerance.
- **Resampled reconstruction:** source pixels or a checkpoint are resampled beyond their native
  resolution; detail is not invented or represented as lossless.
- **Approximate reconstruction:** a dependency or operation cannot be reproduced exactly; identify
  the operation and the reason.

An export report should identify affected layers/operations, output dimensions, color profile,
resampling, and any unsupported or approximated behavior. Do not downgrade the whole document when
only one operation is pixel-native; report the affected region and operation.

## High-DPI and interactive rendering invariant

Zoom is a view transform, not a request to discard source detail. Tile density follows the pixel
footprint at the target zoom and display scale. Before a zoom-in transform appears, the renderer
prepares the target-density tiles for the new viewport. It does not show a lower-density preview
under the stylus or across the visible canvas. If those tiles are not ready, the canvas keeps its last
fully resolved view while the independent input queue continues to collect samples. The stylus tile
and its immediate neighbors receive the first render deadlines.

Pan and zoom may reprioritize work and reuse higher-density tiles. Zooming out can filter those tiles
for display. Lower-density copies belong in offscreen navigation caches and thumbnails, not as
replacements for visible high-DPI tiles. Cache pressure evicts derived copies and never changes the
source resolution or the requested export resolution.

## Required tests

1. Repeated CPU replay with the same dependency closure is byte-identical.
2. CPU and WGSL outputs stay within the operation's declared tolerance.
3. Geometric and procedural operations render consistently at multiple output sizes.
4. Pixel-native exports preserve source pixels at native resolution and explicitly report resampling
   above it.
5. Changing brush/evaluator/color semantics versions changes the dependency key.
6. A changed spatial footprint invalidates every affected tile and no unrelated tile.
7. High-DPI zoom tests verify that tile refinement reaches the requested density around the stylus.
