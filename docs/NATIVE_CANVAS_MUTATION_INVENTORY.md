# Native canvas Android mutation inventory

This is step 1 of "Next implementation order" in `NATIVE_CANVAS_MIGRATION_STATUS.md`: define the
native session as the only document mutation boundary and list every Android path that currently
mutates `CanvasSession`. State at 2026-12-30, branch `main`.

## How this was counted

- `CanvasViewModel.kt` holds the live `CanvasSession` for the visible artwork in `session`. It has
  220 direct `session?.method(` call sites over 198 distinct methods. Some are queries or UI
  settings; the table below groups the paths that change the document or its history.
- `CanvasSurfaceView.kt` sends every touch to `CanvasSession` in `route()`: `touchDown` (line 227),
  `touchMoves` (239), `touchUp` (270), `touchCancel` / `touchCancelOne` (238, 261, 282).
- Other files that own or draw into a `CanvasSession`: `PadSurfaceView.kt:35` (separate pad
  session, `startPad` at `CanvasViewModel.kt:7428`), `DragOut.kt:107,141,158,210` (gallery
  drag-out and package write), `TextRenderer.kt:125`, `TimeLapse.kt`, `StrokeSound.kt`,
  `NativeWindows.kt`.

## What the native side accepts today

`NativeStandardPaintSession` (`crates/core/src/native_session_bridge.rs`) exposes: create/open,
`begin_stroke` / `append_sequenced_samples` / `end_stroke` / `cancel_stroke`, `crop`, `undo`,
`redo`, `can_undo`, `can_redo`, `save`, `trim_memory`, `update_memory`,
`render_tile_rgba16`, history list/restore/delete/rename, and recovery inspection.

`HanaSession.kt` wraps open/create, save, close, stroke begin/append/end/cancel, preview
render, undo/redo, trim, memory budget and the recovery notice. The Android path calls the native
stroke commands only for a single-pointer `ToolKind.PAINT` stroke
(`CanvasViewModel.beginNativeStroke`, line 4248). The stroke is mirrored to a sidecar and drawn
as a separate preview; the visible canvas still draws from `CanvasSession`. `HanaSession.undo()`
and `redo()` call the native `undo`/`redo` only when `CanvasViewModel` detects that the undone
or redone legacy step is a mirrored paint stroke.

## Android paths that mutate CanvasSession

| Area | Android entry points | Native path today | Gap |
|---|---|---|---|
| Paint, erase, smudge, quick shapes | `CanvasSurfaceView.route()` -> `touchDown`/`touchMoves`/`touchUp`/`touchCancel`; `CanvasViewModel.beginNativeStroke` 4248, `endNativeStroke` 4303 | Normal `PAINT` single-pointer strokes only, one native layer; `endNativeStroke` runs after the legacy `touchUp` so the legacy step can be tagged | Erase, smudge, quick shape, multi-pointer and tool-consumed samples are legacy-only |
| Undo / redo | `CanvasViewModel.undo` 8440, `redo` 8531; `session.undo()` ~8461, `session.redo()` ~8546; `textUndoLayer`/`textRedoLayer`; `transformApply(UNDO)` 8454 | `CanvasViewModel` keeps one set of legacy history step ids made by mirrored paint strokes (`CanvasSession.undoStepId`/`redoStepId`, `crates/core/src/lib.rs`) and sends native undo/redo through `HanaSession.undo()`/`redo()` only when that step moves between the legacy undo and redo stacks, then refreshes the preview. A stroke that made no legacy step cancels its native stroke | Legacy-only steps (layers, fill, crop, text, transform, adjustments) are not tracked and never reach native; native history only holds mirrored paint strokes |
| Crop | `cropBegin` 5623, `cropPress`/`cropDrag`/`cropRelease` 5633-5645, crop setters 5650-5671, `cropEnd` 5681 | Bridge `crop` exists; `HanaSession` has no wrapper | Crop is legacy-only; a successful crop stops native mirroring for the open session, since the native session keeps the uncropped canvas |
| Fill, recolour, adjustments, plugin filters | `pourBegin` 9277, `pourEnd` call at 9125, `adjustmentApply` call at 8857, adjustment setters 8664-8925 | None | Legacy-only |
| Selection | `selectTouch` 8975, `selectionTouched` 9000, `selectByColour` 9040, `selectNone` call 9528, `copySelectionToLayer` 9461 | None | Legacy-only |
| Transform | `transformAction` 9652, `transformSetSize` 9670, `transformSetAngle` 9672, `transformMoved` 9658 | None | Legacy-only |
| Layers | `copyLayer` 4517, `cutLayer` 4547, `layerSelectAt` 4642, `layerOpacityTouched` 5048, `deleteAsking` 2705, `duplicateCurrent` 5074, `selectLayer` 10016, `fillLayer` 10201, `layerChange` 10326 | Single native layer only (`NATIVE_LAYER_ID`) | No layer transactions on Android |
| Text | `textTap` call 6316, `setText` call 6336, `textRestyle` 6180, `textSide*` 6382-6393 | None | Legacy-only |
| Brush studio, model, lighting, reference, animation | `studioEnd` call 7524, `studioReset` 7508, model/light calls 2546-2697, animation calls | None | Legacy-only |
| Save and leave | `saveNow` 4114 (`s.save(dir.path)` plus `hana.save()`), `leave` 3784, `onCleared` ~10419 (native save/close, logs `native session teardown finished (cleared)`) | `HanaSession.save()` writes the sidecar only | Android save is authoritative; native file is a sidecar |
| Open and import | `openArtwork` 3511 (`openHanaSession` 4197), `start` 4348, `pictureArtwork` 2466 (`openHanaSession` before `start`, passes the session as `hana`), `importOne` 3042/3090, `importFiles` 3017 | Opens or creates `native.session.sqlite` on `openArtwork` and on `pictureArtwork`; an imported picture gets a native session and logs both open and teardown on leave; a model artwork gets no native session, since its texture sets have no native equivalent | `pictureArtwork` drops the recovery notice when the session is unavailable, and still opens the legacy canvas without a native session |
| Export and drag-out | `exportFiles` 7922, `DragOut.kt:107,141` | None | Reads the legacy canvas only |

## Boundary rule from the plan

Every accepted tool operation must be a durable native transaction or be rejected before the UI
reports it as accepted. No silent legacy-only mutation. Android must consume the same session's
rendered revision before legacy ownership can be removed.

## Next steps after this inventory

1. Pick the next mutation family that fits the native contract (stroke types beyond normal paint:
   erase, smudge, quick shapes) and route Android callbacks for it through `HanaSession`
   transactions. Undo/redo now mirrors only tracked paint-stroke steps.
2. Then move the visible surface to native render revisions (`NATIVE_CANVAS_MIGRATION_STATUS.md`
   next step 2).
