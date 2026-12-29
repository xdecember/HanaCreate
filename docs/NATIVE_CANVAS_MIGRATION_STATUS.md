# Native canvas migration status

This is the current implementation status, not a target architecture summary. Update it when ownership moves between the legacy Android canvas and the HanaCreate-native session.

## Verified repository state

- Branch: `main`, tracking `origin/main`.
- Current branch state at 2026-12-29: `main` is 23 commits ahead and 0 behind `origin/main`; the worktree is clean and `git stash list` is empty. The prior rebase is already reflected in the current history. No additional pull, rebase, merge or push is needed for this state.
- The previous recovery-status commit `608b897d` is present as rebased commit `b6c5b4b5`.

## Migration priorities

| Priority | Work | Status | Evidence / remaining condition |
|---|---|---|---|
| P0 | Replace the legacy canvas as the authoritative document editor | Outstanding | `CanvasViewModel` still owns `CanvasSession`; `CanvasSurfaceView` routes editing to it. `HanaSession` is a sidecar. |
| P0 | Connect native rendering and compositing to the visible canvas | Outstanding | `HanaSession.previewImage()` renders a bounded CPU preview after native stroke completion. It is presented separately; the visible canvas is still the legacy renderer. The new renderer's GPU kernels are not the Android surface renderer. |
| P0 | Integrate recovery decisions with actual document opening and editing | Partial | `openArtwork()` checks the native sidecar and holds the legacy canvas behind a recovery decision when the report is not complete. This is an acknowledgement gate, not a merge of native edits into the visible artwork. |
| P0 | Make all accepted editing operations durable and recoverable | Outstanding | Android mirrors only supported normal-paint strokes. Native session APIs include durable transactions, undo/redo and crop, but the Android editing path does not route all tools and document mutations through them. |
| P1 | Verify crash recovery through Android process termination and reopening | Outstanding | Rust tests cover journal replay and interrupted-stroke completion on reopen. This is not an Android process-kill/relaunch test. No ADB server/device or emulator was available during this review. |
| P1 | Complete GPU/device-loss reconstruction | Outstanding | The native session can regenerate CPU-rendered tiles from document state; Android has not connected a native GPU renderer/device lifecycle to the visible surface and has no end-to-end device-loss test. |
| P1 | Migrate crop and other document operations | Partial | `HanaCreateSession::crop()` journals a native crop transaction and has session tests. Android crop still uses the legacy canvas path; the operation is not yet integrated end-to-end. |
| P1 | Retire duplicate legacy/native document ownership | Outstanding | Legacy `CanvasSession` and native `HanaSession` remain separate owners with separate persistence. Retire the legacy path only after native parity, migration and recovery gates pass. |

## Implemented native foundations

- The native session stores a document checkpoint and durable edit journal in SQLite.
- Accepted native input commands are ordered; journal dependencies are persisted before document mutation.
- Reopening the native session replays pending journal edits. The bridge finishes a durably journaled interrupted stroke as a normal undoable transaction.
- Native session APIs provide document transactions, undo/redo, crop, history snapshots, recovery reports, CPU tile rendering and resource-budget trimming.
- Android serializes native input, saves and teardown through its work queue and requires a decision before continuing when sidecar recovery is incomplete. Per-artwork teardown counts prevent reopening an artwork while its own queued close is pending, without allowing a different artwork’s close to overwrite that identity.

These foundations do not make the native sidecar authoritative while the visible canvas and most editing tools still use `CanvasSession`.

## Required end-to-end gates

1. One document/session identity owns the artwork graph, editing transactions, undo/redo and persistence. The Android surface must display that same session's rendered revision.
2. Every accepted tool operation must either be represented by a durable native command or be rejected before the UI reports it as accepted. No silent legacy-only mutations.
3. Opening must inspect, replay and verify the authoritative document before enabling editing. Recovery must restore the actual visible document, not merely report on a parallel sidecar.
4. Kill the Android process during an active stroke, after journal acknowledgement, during checkpoint publication and during crop/transform. Relaunch and verify the visible result, undo history and prior committed generation.
5. Lose/recreate the GPU device while an artwork is open. Rebuild disposable GPU resources from the authoritative CPU/document state without leaving the canvas or losing accepted edits.
6. Run import, save/reopen, export, undo/redo, crop, selection, transform, layers, plugins and brush parity fixtures against the native session before removing legacy ownership.

## Next implementation order

1. Define the native session as the only document mutation boundary and inventory every Android tool callback that currently mutates `CanvasSession`.
2. Port the visible surface to consume immutable native render revisions; keep the legacy surface only as a temporary compatibility path behind explicit parity tests.
3. Route each supported tool through typed native transactions and durable journal acceptance. Do not mirror only a subset while claiming the document is native.
4. Migrate crop, transform, selection, layer operations and undo/redo through that same boundary.
5. Add Android instrumentation tests for process death/reopen and GPU surface/device recreation; run them on an emulator or physical Android device.
6. Remove duplicate legacy ownership only after the end-to-end gates above pass.
