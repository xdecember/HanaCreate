# Upstream review: 2026-12-22

Status: reviewed upstream `bearcraft-studios/procraft` main at `2c47a2b6` (2026-12-21).
This review follows the policy in [HANACREATE_ENGINE_REWRITE_PLAN.md](HANACREATE_ENGINE_REWRITE_PLAN.md).
Upstream is a reference source. HanaCreate does not merge upstream main.

## Range and method

- Merge base: `237022d2a42e` (2026-11-23).
- Upstream range: 466 commits from 2026-11-24 to 2026-12-21. The net diff touches 1719 files with +393,353 and -22,565 lines.
- Local main has 80 commits since the merge base, including the native document, engine, renderer, storage, session and bridge crates, CLIP import, Android native session, branding and docs.
- 359 of the 466 upstream commits touch at least one file that local main also changed. Direct cherry-picks conflict widely.
- The review tested 71 candidate fixes with `git cherry-pick --no-commit` in a temporary worktree against main. 11 applied cleanly. The rest conflicted or depended on upstream-only files and refactors such as `pocket/`, `crates/craft-plugin-host`, the new history format or the new GPU pass model.
- No code from this review was applied or committed. The selected references are pinned in `tools/refresh-procraft-reference.sh`.

## Disposition summary

| Disposition | Commits | Meaning |
| --- | ---: | --- |
| BRING | 11 | Applies cleanly to main right now. Self-contained, high-value fix for the current Android tablet app or desktop app. |
| BACKPORT | 46 | High-value fix that needs a manual backport because local files moved or the fix depends on upstream-only code. |
| REFERENCE | 247 | Design evidence, tests or regression scenarios for the native HanaCreate crates, or unselected engine/core work kept for a later port if migration still needs it. Do not port the legacy code wholesale. |
| FEATURE | 22 | Product feature to schedule deliberately. Too large or too broad for a migration cherry-pick. |
| LATER | 42 | Valid upstream fix or small feature that is not on this shortlist. Revisit if the priority changes. |
| SKIP | 98 | Out of scope for HanaCreate product identity or platform direction. |

## What to bring now: 11 clean cherry-picks

All 11 applied cleanly with `git cherry-pick --no-commit` against local `main`.
Suggested order: Android input and UI first, then core touch/liquify/layers, then desktop.

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `19fcecaeb571` | 2026-11-24 | 6 | fix(gallery): new artworks stay in the gallery whatever moment the app ends, no recovery needed (#380) | New artworks stay in the gallery when the app ends at any moment. Core gallery fix covering desktop and Android. |
| `2042079a51b4` | 2026-11-25 | 3 | fix(android): a picture cut or copied stays out of the keyboard's clipboard (#403) | Cut or copied artwork stays out of the system keyboard clipboard. Small Android privacy fix. |
| `26e9df72b7e1` | 2026-11-25 | 1 | fix(touch): two fingers that turn or move the canvas no longer undo (#393) | Two fingers that rotate or move the canvas no longer trigger undo. Core touch fix with tests. |
| `03eeb0950e49` | 2026-11-28 | 3 | fix(layers): changes made before the canvas shows are kept (#414) | Layer changes made before the canvas appears are kept. Prevents lost edits during open. |
| `7414a95ac318` | 2026-11-29 | 5 | fix(android): a pen side button sent as a stylus key works as the pen button (#440) | Android pen side button sent as a stylus key acts as the pen button. Includes PenKeysTest. Directly affects S Pen/tablet use. |
| `78781130367b` | 2026-11-29 | 3 | fix(layers): a dragged layer row stays under the finger (#452) | A dragged layer row stays under the finger. Android layer panel interaction fix. |
| `982441e13ddc` | 2026-11-29 | 1 | fix(touch): hover touch takes a finger as the S Pen leaves | Hover touch takes a finger as the S Pen leaves. Prevents stuck touch state on Android tablets. |
| `271ee5866b02` | 2026-11-30 | 3 | fix(desktop): Wayland pens draw quick taps, end a stroke when unplugged, and pucks draw at full pressure | Desktop Wayland pens draw quick taps, end strokes when unplugged, and pucks draw full pressure. |
| `5783eec0d81b` | 2026-11-30 | 4 | fix(desktop): tablet pens such as XP-Pen tap undo and redo reliably, and Space panning survives repeated keys | Desktop XP-Pen pens tap undo and redo reliably, and Space panning survives repeated keys. |
| `c39a5b82e944` | 2026-12-07 | 2 | fix(adjustments): Curves' Alpha chooses Alpha on Android, not Blue (discord) | Curves Alpha selects Alpha on Android instead of Blue. Includes CurveChannelTest. |
| `e6782548f8d3` | 2026-12-21 | 1 | fix(liquify): Push with a small size and any distortion no longer ends the app | Liquify Push with a small size and any distortion no longer crashes. Small core fix with regression test. |

## Backport shortlist

These fixes matter to the current product but conflict with local main or depend on upstream files that HanaCreate does not have.
Adapt them by hand onto the local legacy path, with their tests.
Do not pull in the surrounding upstream refactors.

### Android tablet input and UI

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `eab3862a07b1` | 2026-11-25 | 2 | fix(animation): Settings no longer crashes on a bar narrower than its popover (#392) | Settings no longer crashes on a bar narrower than its popover (#392). |
| `ea51ed93992b` | 2026-11-28 | 3 | fix(pen): a button held to erase erases while held and does its action when pressed (#432) | A pen button held to erase erases while held. |
| `22e7b6995679` | 2026-11-29 | 3 | fix(touch): two-finger undo works right after the pen and never sticks (#461) | Two-finger undo works right after the pen and never sticks. Conflicts with local touch.rs. |
| `cd54cf76f129` | 2026-11-30 | 6 | fix(android): bars and buttons keep clear of the camera cutout (#468) | Android bars and buttons keep clear of the camera cutout. Conflicts in Chrome.kt/AppRoot.kt. |
| `62e14336a162` | 2026-12-01 | 6 | fix(touch): three-finger scrubs and swipes clear and copy as they should, a pinch never flashes the brush outline, and a pen's eraser switch shows in the top bar | Three-finger scrubs and swipes clear/copy correctly; pinch no longer flashes the brush outline. |
| `4aa1e4407d44` | 2026-12-02 | 3 | fix(android): pen tablets that give their pen as a finger (Huion, Gaomon, UGEE, XP-Pen) paint as the pen | Huion, Gaomon, UGEE and XP-Pen tablets report the pen as a finger. Conflicted in CanvasSurfaceView.kt; needs a small manual backport. |
| `528f881ea22e` | 2026-12-02 | 1 | fix(touch): the brush outline follows the pen while a heavy frame still holds the canvas (#490) | Brush outline follows the pen while a heavy frame holds the canvas. |
| `322246708dbc` | 2026-12-05 | 2 | fix(interface): Undo held to the start of the history stops repeating instead of undoing every new stroke | Undo held at the start of history stops repeating instead of undoing every new stroke. |
| `98ff812a3c4a` | 2026-12-06 | 3 | fix(canvas): a swipe the system takes for navigation leaves no stroke (discord) | A system navigation swipe leaves no stray stroke. |
| `32a1e21f4183` | 2026-12-13 | 11 | fix(input): a pen's touches never reach the system's motion predictor, its odd values are made plain, and each pen's ranges are logged once (discord) | Pen touches skip the system motion predictor and odd values are made plain. Important input hygiene for the native session. |
| `efb7dcbb914f` | 2026-12-14 | 3 | fix(canvas): touches reach the canvas again after a pen hovers over it, the late-joined touch only listening (#573, #574) | Touches work again after a pen hovers. Depends on upstream JoinedTouch.kt, which local main does not have. |
| `834db653fb8c` | 2026-12-15 | 2 | fix(touch): a hand by the pen held over the canvas never moves the canvas or undoes (discord) | A hand resting by a held pen never moves the canvas or undoes. |
| `c6e91f4820ae` | 2026-12-20 | 7 | fix(android): the hovering brush cursor stays shown for pens that only tell near or far, as a finger's gesture ends, and for the tiniest brushes (#623) | Hovering cursor stays visible for pens that only report near/far and for tiny brushes. |

### Save, undo history and gallery data safety

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `a67ce3731ca6` | 2026-11-28 | 31 | fix(export): exports stop on Cancel and give up instead of hanging, saves are written whole (#419) | Exports stop on Cancel, give up instead of hanging, and saves are written whole. High-value data integrity fix; 31 files conflict. |
| `bb360b24f5a0` | 2026-11-29 | 4 | fix(core): empty layers save as bytes, not kilobytes | Empty layers save as bytes instead of kilobytes. |
| `f8f71dee0e9e` | 2026-12-01 | 8 | fix(gallery): whole artworks left with an import note are kept, and artworks it can't read are kept, listed and told once | Gallery keeps unreadable artworks and artworks left with an import note. |
| `66fe6145b04f` | 2026-12-03 | 12 | feat(gallery): each artwork keeps an earlier version to restore, and deletes on the desktop go to the system's trash (discord) | Each artwork keeps an earlier version to restore, and desktop deletes go to the system trash. |
| `27e836b6bd9d` | 2026-12-06 | 18 | feat(transform): keep paint moved off the canvas (#525) | Paint moved off the canvas is kept (#525). |
| `9939c7f0f8b3` | 2026-12-06 | 14 | feat(transform): paint moved off the canvas kept only with its new setting on, in a format older versions open (#525) | Off-canvas paint retention becomes an opt-in setting with an older-readable format (#525). |
| `b0b4bed2ad03` | 2026-12-06 | 12 | feat(projects): save undo and redo with ProCraft projects, the history in its own file kept on the device (#523) | Project undo/redo history is stored in its own file on the device (#523). Merged upstream after the tracked PR ref. |
| `503a27da7f65` | 2026-12-13 | 5 | fix(core): background work that panics no longer stops for good: time-lapse frames, big brush pictures, plugin folders and the kept colours | Background work that panics no longer stops time-lapse, brush pictures, folders or kept colours for good. |
| `4cab384a257f` | 2026-12-20 | 22 | fix(storage): an artwork's saved undo history takes a small part of the room it did, and a save writes only what is new of it instead of all of it again: an eighth on a painted canvas, a ninth on a sketch, 48 MB at most, none where the device is nearly full, and what earlier versions kept still opens (discord) | Saved undo history shrinks to a small part of its size and saves write only new data, capped at 48 MB. Large 22-file change; key reference for native storage. |
| `f205d78d626b` | 2026-12-21 | 6 | fix(history): an undo step that can't give back a plugin layer's items or paint kept off the canvas is neither kept nor opened, and one read back empties no layer's data | Undo steps that cannot restore plugin-layer items or off-canvas paint are rejected safely and do not empty layer data. |

### GPU and memory reliability

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `4357b5ad70bf` | 2026-11-24 | 20 | fix(gpu): no more boxes of stale colour on Iris Xe with Direct3D 12: new textures are cleared as they are made, and icons go up without all-clear blocks (#386) | Textures are cleared on creation on Iris Xe Direct3D 12; icons upload without stale blocks (#386). |
| `ee1d3be5f034` | 2026-11-25 | 21 | fix(gpu): a lost GPU device keeps the last save and reopens the artwork, Vulkan lost at open falls back to OpenGL ES, and dual brushes aren't carried on little memory (Mali) | Lost GPU device keeps the last save and reopens the artwork; Vulkan loss at open falls back to GLES; Mali dual-brush memory limit. |
| `f74d141bb29e` | 2026-11-26 | 6 | fix(gpu): heavy brushes and long sessions level off in memory (#416) | Heavy brushes and long sessions level off in GPU memory (#416). |
| `fe12e102ad54` | 2026-12-02 | 8 | fix(core): the layers' GPU memory comes down after a run ended for its memory, and back up after runs that end well | Layer GPU memory comes down after a memory-driven run ends and comes back after good runs. |
| `712d390f0b34` | 2026-12-03 | 3 | fix(gpu): every computer's GPU clears each new texture as it is made, so a cropped or reopened artwork never shows or saves stale memory (discord) | Every GPU clears each new texture on creation, so cropped or reopened artwork never shows or saves stale memory. |
| `4ea5e9cbbf02` | 2026-12-15 | 3 | fix(gpu): wet paint no longer leaves blocks of old memory on Adreno's OpenGL ES, and a check at start clears new textures wherever they come out stale (discord) | Wet paint no longer leaves stale blocks on Adreno OpenGL ES; startup check clears new textures. |
| `f8e286c3ae6f` | 2026-12-20 | 9 | fix(memory): an artwork opened for a preview, an export or a package has its canvas made one at a time and lets it go when another opens, and an artwork left as it opens is made no further (#617) | Preview/export/package canvases are built one at a time and released (#617). |
| `fe0a3af9d1a8` | 2026-12-20 | 2 | fix(memory): a group of more layers than fit on the GPU is composited a few layers at a time, not all of them at once (#617) | A layer group larger than GPU capacity is composited a few layers at a time (#617). |

### Core UX and crash fixes

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `6304b21c3f40` | 2026-11-25 | 9 | fix(colour): the current colour is kept as it changes, so a force-stop no longer loses it | Current colour is kept as it changes, so a force-stop no longer loses it. |
| `7a66215e60cb` | 2026-11-29 | 6 | fix(animation): timeline pictures show on open and playback keeps its beat (#445) | Animation timeline pictures show on open and playback keeps its beat (#445). |
| `f4624727d1a0` | 2026-11-30 | 10 | fix(layers): dragging layers no longer groups them by accident or flickers, and a group of every layer can be deleted | Dragging layers no longer groups them by accident or flickers; a group of every layer can be deleted. |
| `8853c13421f4` | 2026-12-01 | 9 | feat(adjustments): hold Preview to compare the layer before and after (#477) | Hold Preview to compare a layer before and after an adjustment (#477). |
| `cba5420dcf65` | 2026-12-02 | 10 | fix(crop): snapping in Crop and Resize reaches 25 points, takes the frame's middle and the picture's sides, and shows its guides (#488) | Crop and Resize snapping reaches 25 points, uses frame/picture anchors, and shows guides (#488). |
| `61e1064519b6` | 2026-12-15 | 20 | fix: a text layer stays text through a transform, Edit Text working after; distorted or warped it is rasterized and said so (discord) | A text layer stays text through a transform; distorted or warped text is explicitly rasterized. |

### Desktop

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `242af77aa6bb` | 2026-12-01 | 1 | fix(desktop): a tablet driver's crash turns WinTab off in that build only, not in every later build of its version | Desktop WinTab crash disables WinTab only for that build, not every later build. |
| `c70e7ca92ccf` | 2026-12-05 | 2 | fix(desktop): a new build or GPU driver tries the first graphics backend again once, instead of keeping a fallback for good | Desktop: a new build or GPU driver retries the first graphics backend once. |
| `46efc381fe3d` | 2026-12-13 | 3 | fix(desktop): the first start after an update shows the window once it can draw, opens WinTab after the first frame and restarts a start stuck 30 s (discord) | Desktop first start after update shows the window when it can draw and recovers a start stuck for 30 s. |
| `75efef4bb0ba` | 2026-12-17 | 1 | fix(desktop): a tablet driver's crash or hang in WinTab starts the app again without WinTab and no longer moves it off its graphics backend (#604) | Desktop WinTab crash or hang restarts the app without WinTab (#604). |
| `a0e51d51ab4e` | 2026-12-19 | 5 | fix(desktop): Chinese, Japanese, Korean, Arabic and other scripts show on every Linux whose fonts are not in /usr/share/fonts, NixOS first: the folders the system names itself are looked in too, and fonts with every weight in one file are known | Linux desktop finds fonts outside /usr/share/fonts and knows single-file multi-weight fonts. |
| `0158d6467a91` | 2026-12-21 | 12 | fix(desktop): popovers and sliders with no room for them no longer end the app | Desktop popovers and sliders with no room no longer crash the app. |
| `4b5e820a07df` | 2026-12-21 | 1 | fix(desktop): answering No to deleting an artwork for good keeps it | Desktop: answering No to permanent delete keeps the artwork. Depends on upstream trash.rs from 66fe6145. |

### Build performance

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `3f31677578c4` | 2026-12-19 | 1 | perf(build): tests and lints no longer compile the whole core again each time: a debug build isn't named by its commit, whose record git writes at every look | Debug builds are not named by git commit, so tests and lints stop recompiling the whole core after a git look. |
| `54e358c947bb` | 2026-12-19 | 1 | perf(build): an app's build no longer compiles the whole core again after a look at git: where HEAD was is watched, not the index its own look writes | Build watches HEAD instead of the git index, so app builds stop recompiling the core after a git look. |

## Reference for the native engine rewrite

These commits are not candidates for the legacy path.
Keep them as design evidence, test cases and regression scenarios for `hanacreate-document`, `hanacreate-engine`, `hanacreate-renderer` and `hanacreate-storage`.

- **Stroke pipeline and latency (#554 series).** `3a56f071`, `0bcb849d`, `3e4ddaf2`, `83572f9b`, `3c98ba52`, `6ffefb24`, `67d6e4d9`, `a9c6c9bc`, `978e56de`, `cab1062d`, `0c4b2e2d`, `b0ec80eb`. The series moves heavy-stamp work into GPU-sized pieces, avoids copies, keeps unfinished strokes visible at pen lift and adds lag telemetry. Use the problem model and acceptance cases, not the legacy shader structure.
- **Renderer memory admission and compositing.** `f74d141b`, `fe12e102`, `fe0a3af9`, `f8e286c3`, `42306496`, `097073ca`, `7ab3c57b`, `d4574a8b`. Bounded per-layer and per-run memory, layer-group chunk compositing, and releasing canvases after preview/export.
- **Device capability fallbacks.** `d8052827`, `3d37cb96`, `9d7e5741`, `4cfee9ae`, `1a5e2b5c`, `fbdddbb0`, `7d1a8ba6`, `c70e7ca9`, `ee1d3be5`. Replace vendor-name checks with capability tests where possible. Each retained quirk needs a predicate, evidence and removal condition.
- **Zoomed-out display and sampling.** `5db25ff8`, `61f31838`, `64ebd8a6`, `c5269f3b`. LOD copies, bounded taps and avoiding unnecessary under-layer reads.
- **Texture freshness and stale GPU memory.** `712d390f`, `4357b5ad`, `4ea5e9cb`. New textures must be cleared on creation on every backend. This is a correctness rule, not a device quirk.
- **History and storage compaction.** `b0b4bed2`, `4cab384a`, `f205d78d`. Incremental history files, size caps and safe rejection of history entries that cannot be restored. Map these goals onto the native SQLite journal and package instead of copying the legacy format.
- **Rust state size and ownership.** `8c9220df`, `2c47a2b6`. Box large enum payloads and keep session state small enough to move. Good lint or review check for the native session types.
- **Brush rendering and texture pictures.** `af54636a`, `a9c6c9bc`, `41b92671`, `c81d656c`, `063ca7fe`. Round-tip antialiasing, texture generation and cheaper stamp paths.
- **Diagnostics and measurement.** `5e6a1d65`, `67d6e4d9`, `bc711b8a`, `798d2155`, `35a9b031`, `dadc4e1d`. Stroke path from pen to screen, lag tables and bounded log fields. HanaCreate's reliability phase asks for the same measurements.
- **Tests worth copying as scenarios.** `798d2155` (lag model), `e4d902f8` (wet/rule-laid determinism), `5a0bdefe` (wet paint responsiveness), `8d0846df` (no black frames or NaN under transforms), `fafad291` (brush fallback messaging).

## Product features to schedule

| Area | Commits | Scope |
| --- | --- | --- |
| 29-language UI and language picker (#487) | `273cdab3`, `4810a2fd`, `8d64eaf4`, `156964f7`, `c28ee749`, `4bc5f923` | Large: about 398 files and 114k lines including catalogs, Android resource generation, iOS wiring, desktop layout fixes and `tools/check_i18n.py`. Needs its own plan and translation ownership. |
| Plugin v2, SDK and shared plugin host | `2ff29899`, `bcb512d4`, `c2718a96`, `8b10e9cf`, `f489bcae`, `9d1d4f1d`, `96f978f4`, `42cc062d`, `840ad6d9`, `16d3aeeb`, `09086691` | New `crates/craft-plugin-host`, `sdk/`, WIT interfaces, permissions, Restricted and safe modes, Cranelift JIT on 64-bit Android and desktop, wasmi elsewhere. Strategic decision first: JIT on Android, plugin sandbox and HanaCreate's own plugin identity. |
| ibisPaint QR brush import | `0cb11fac`, `48694cb6`, `d228d084`, `fafad291` | Reads a QR picture into the brush model (`crates/engine/src/ibis.rs`, `brush_files.rs`) and ships a bundled QR brush plugin. Fits HanaCreate's brush interoperability work. |
| Krita tools reference pictures | `67b52202` | Turns Krita Brushes into Krita tools with reference pictures and `.krf` sets. |
| Stock texture regeneration | `41b92671` | Stock grain stand-ins from measured spectra. The full-resolution stock artwork commit `0efaf444` touches 309 files, mostly binary assets, including a 61 MB quick-look archive; HanaCreate owns its assets and provenance, so keep it out unless separately approved. |
| Gallery earlier version and desktop trash | `66fe6145` | Also on the backport shortlist. In the native product this belongs to Version History, not to a copy of the legacy file logic. |

Skip the plugin store work (`52d7bd43`, `334099e8`, `b6af1696`, `3b397a06`, `0b37040c`). It reads upstream's plugin list repository and carries upstream product identity.

## Skip

- **ProCraft Pocket phone app.** About 49 commits, `pocket/` (131 files, about 33k lines), Android product flavors, shared interface libraries and phone layouts (`ec62857a`, `8db4c042`, `d1d09d05`, `5f777186`, `2840c684`, `ff75034a`, `3c2d4fec` and others). HanaCreate has no phone interface and targets tablets first. The shared-Kotlin refactors exist only to serve two interfaces.
- **Upstream identity, README, icons, releases, nightly CI and packaging.** Repo move to `bearcraft-studios`, Discord links, icon experiments, `v0.0.9-beta` tags, release workflows, Mac runner and nightly notes. HanaCreate owns its name, package ID, assets and release pipeline.
- **Plugin store, upstream catalog and other-app plugin packaging.** `6998bd6a` (brush engine plugin for other apps), `3f4812ca` (ToonCraft naming), plugin store and README-picture work.
- **iOS-only fixes.** 7 commits (`9e696baf`, `51008d74`, `a8c885af`, `b6d763d3`, `4a2dcbf4`, `2a9cd590`, `e6fd3d8c`). Revisit if iPad becomes a release target.
- **Full-resolution stock artwork assets.** `0efaf444` and `assets/stock-sources/`. Asset provenance and app size are product decisions outside this review.

## Upstream PR status

- `#523` merged as `b0b4bed2`; follow-ups include `f205d78d` and `4cab384a`.
- `#525` merged as `27e836b6` and `9939c7f0`.
- The tracked PR refs for `#523` and `#525` are not ancestors of `upstream/main` because upstream integrates through commit series. Use the commit SHAs.
- `#473` and `#478` are still not in `upstream/main`. Their pinned head refs remain open references.
- Latest upstream tag at review: `v0.0.9-beta-nightly.20261219.1` (2026-12-19, `b06e51f8`), pinned at `refs/hanacreate/procraft/tag/v0.0.9-beta-nightly.20261219.1`. The latest stable upstream tag is `v0.0.9-beta` (release commit `f800b66b`, 2026-12-13). These are upstream releases, not HanaCreate releases.

## How this review is recorded

- `tools/refresh-procraft-reference.sh` pins the selected new commits under `refs/hanacreate/procraft/commit/<12>` and the latest upstream tag under `refs/hanacreate/procraft/tag/<tag>`. Run it to refresh refs. It never merges or checks out anything.
- [HANACREATE_ENGINE_REWRITE_PLAN.md](HANACREATE_ENGINE_REWRITE_PLAN.md) links to this review.
- This document lists every upstream commit in the appendix so a later reader can audit any decision.

## Appendix: all 466 upstream commits

Disposition legend: BRING, BACKPORT, REFERENCE, FEATURE, LATER, SKIP.

| Commit | Date | Area | Disposition | Subject |
| --- | --- | --- | --- | --- |
| `0d6c43308697` | 2026-11-24 | plugins-v2/store | SKIP | fix(plugins): Edit layout 1.1.0 reaches installed apps; bars turn about the finger and never let a press through, solid floating windows on Android, torn windows and the Tool Belt follow the finger |
| `19eeba86b32c` | 2026-11-24 | core | REFERENCE | fix(library): a held brush's menu shows at 0.33 s while held, and only a move soon after drags the brush |
| `19fcecaeb571` | 2026-11-24 | core | BRING | fix(gallery): new artworks stay in the gallery whatever moment the app ends, no recovery needed (#380) |
| `1fb2a8d5b42a` | 2026-11-24 | desktop-only | LATER | fix(desktop): a Mac's window no longer stays black after full screen, and Project canvas on a Mac fills its display without a full screen space |
| `2e0c8acd7e3a` | 2026-11-24 | core | REFERENCE | chore(release): v0.0.8-beta |
| `4357b5ad70bf` | 2026-11-24 | gpu/engine | BACKPORT | fix(gpu): no more boxes of stale colour on Iris Xe with Direct3D 12: new textures are cleared as they are made, and icons go up without all-clear blocks (#386) |
| `468db42d61db` | 2026-11-24 | plugins-v2/store | SKIP | fix(brushes): imported soft round tips stay soft after a restart, and shared round brushes keep their width (#383) |
| `49380bc512d0` | 2026-11-24 | gpu/engine | REFERENCE | fix(ios): the iPad's panels, menus, rename, side bar and Drawing Pad as measured, time spent counted only while active, and the Reference window first sized as the canvas |
| `4e8be6f24311` | 2026-11-24 | core | REFERENCE | fix: native crashes logged on every desktop, an artwork left lets go of all its memory, and the crash question says a crash |
| `51008d74560f` | 2026-11-24 | ios-only | SKIP | fix(ios): an artwork opened from the gallery is let go once it is left, and no brush menu or swipe buttons once a brush is dragged |
| `5cea0bb035b1` | 2026-11-24 | core | REFERENCE | fix: the desktop asks in its own alerts, a feature's brush set hides while it is off, plugin switches and lasso fills run quicker, and older artworks reopen turned |
| `8c5e8ef466b1` | 2026-11-24 | core | REFERENCE | fix(library): a held brush still lifts when moved up to 0.37 s after its menu shows, and on the iPad a slide right closes a brush row's buttons |
| `978e56defe55` | 2026-11-24 | gpu/engine | REFERENCE | fix(gpu): a heavy brush's stamps are laid a frame's share of the GPU at a time, so no frame waits seconds |
| `9d3fb6b7394f` | 2026-11-24 | core | REFERENCE | fix(library): brushes let go on a brush land above or below it, and on the iPad a brush held over a set opens it (#381) |
| `9d9879ab9776` | 2026-11-24 | plugins-v2/store | SKIP | feat(plugins): Storage folder, artworks and time-lapse videos kept in a folder and brought in from it (interface 22) (#312) |
| `9e696baf579d` | 2026-11-24 | ios-only | SKIP | fix(ios): the folded colour window's tab is dragged with the finger's point and how far it went |
| `a6462e224183` | 2026-11-24 | plugins-v2/store | SKIP | fix(plugins): Edit layout: either tab tears out of a window, panels wholly solid over floating windows, collapse buttons clear of the Tool Belt |
| `a8c885afb5b6` | 2026-11-24 | ios-only | SKIP | fix(ios): the Gallery button no longer holds a canvas left, and the log says when it goes |
| `a9c6c9bcea03` | 2026-11-24 | gpu/engine | REFERENCE | perf: a dual brush's second goes back to a mark at its end, and a stroke begun as its brush's pictures draw lets the frames go on |
| `b6d763d30bb1` | 2026-11-24 | ios-only | SKIP | fix(ios): panels and windows solid while Edit layout floats the panels |
| `d443afb95761` | 2026-11-24 | plugins-v2/store | SKIP | feat(plugins): Edit Layout's window tabs, Tool Belt and Collapse to edge, bars squared only at the edges they touch, and presses kept off the canvas |
| `034917823b63` | 2026-11-25 | gpu/engine | REFERENCE | fix(gpu): texture copies are drawn on PowerVR's OpenGL ES, so the whole canvas shows, not only boxes round new strokes |
| `0bcd2a14821f` | 2026-11-25 | core | REFERENCE | feat(colours): the second colour is kept from one run to the next |
| `2042079a51b4` | 2026-11-25 | android-only | BRING | fix(android): a picture cut or copied stays out of the keyboard's clipboard (#403) |
| `26e9df72b7e1` | 2026-11-25 | core | BRING | fix(touch): two fingers that turn or move the canvas no longer undo (#393) |
| `3aa3976fab8d` | 2026-11-25 | core | REFERENCE | fix(studio): the drawing pad no longer stops showing after a setting changes (#404) |
| `522bce0dc6f7` | 2026-11-25 | android-only | LATER | fix(library): brush, set and card menus show in the frame they open, a held brush's menu as the hold is reached |
| `5425d7bdc7a5` | 2026-11-25 | gpu/engine | REFERENCE | fix(library): the pictures the sample strokes draw go when the library closes |
| `6304b21c3f40` | 2026-11-25 | core | BACKPORT | fix(colour): the current colour is kept as it changes, so a force-stop no longer loses it |
| `684d68646053` | 2026-11-25 | gpu/engine | REFERENCE | fix(library): brush previews give their memory back when the library closes or goes idle, and Android keeps preview pictures by free memory |
| `811cf837e1dc` | 2026-11-25 | core | REFERENCE | fix(library): the brush menu timed from the touch, no late swipe open, spring-open and search picks as measured, and a set never chosen in takes its first brush |
| `814084fd7f0a` | 2026-11-25 | gpu/engine | REFERENCE | fix(gpu): dual brushes built up by their rule draw right on Adreno and keep their fast pass, a rule pass for each rule |
| `b5486737a9fe` | 2026-11-25 | gpu/engine | REFERENCE | fix(brushes): Krita brushes take the app's Pressure and Smoothing (stabilisation, motion filtering, pressure smoothing) while the Krita plugin is on |
| `cab1062d358e` | 2026-11-25 | gpu/engine | REFERENCE | fix(gpu): strokes keep under the pen on a slow GPU, each frame laying what came since the last within 150 ms of it |
| `cc1c78f8b5dc` | 2026-11-25 | gpu/engine | REFERENCE | fix(gpu): dual brushes built up by their rule draw whole on a GPU that lays the carried pass wrong (Adreno) |
| `eab3862a07b1` | 2026-11-25 | android-only | BACKPORT | fix(animation): Settings no longer crashes on a bar narrower than its popover (#392) |
| `ee1d3be5f034` | 2026-11-25 | gpu/engine | BACKPORT | fix(gpu): a lost GPU device keeps the last save and reopens the artwork, Vulkan lost at open falls back to OpenGL ES, and dual brushes aren't carried on little memory (Mali) |
| `fa424348bd0f` | 2026-11-25 | core | REFERENCE | test(liquify): two-finger taps undo finger strokes one at a time and Liquify stays open (#390) |
| `face4397f124` | 2026-11-25 | gpu/engine | REFERENCE | fix(gpu): dual brushes and paint laid in place show their tip up to the pen |
| `0c4b2e2d3700` | 2026-11-26 | gpu/engine | REFERENCE | fix(core): no more freezes at a heavy stroke's end: the app's thread never waits long on the canvas |
| `122dc96ce944` | 2026-11-26 | gpu/engine | REFERENCE | fix(quickshape): a heavy brush's shape follows the drag without hanging the app |
| `35870597ac4f` | 2026-11-26 | gpu/engine | REFERENCE | fix(adjustments): Gaussian Blur as wide as its amount says, on a layer and painted on |
| `41f0a2a6f961` | 2026-11-26 | gpu/engine | REFERENCE | fix(ios): an ordinary Pencil press paints at full pressure, a harder one past it |
| `49c702e6132c` | 2026-11-26 | core | REFERENCE | fix(ios): side sliders jump to a touch landing off the thumb |
| `51043efebd45` | 2026-11-26 | plugins-v2/store | SKIP | fix(quickshape): circles keep their size and loops snap to ellipses, with the drawing pad, fill and brush sound fixes (#411) |
| `5cd42b8e277d` | 2026-11-26 | gpu/engine | REFERENCE | fix(desktop): an entry-level graphics card gives way to a recent integrated GPU and keeps to its memory (#379) |
| `6dd76bc7b012` | 2026-11-26 | core | REFERENCE | fix(ios): three fingers on the canvas undo and redo again, never the system's editing gestures |
| `7223998d6721` | 2026-11-26 | tools/build | LATER | feat(icons): undo and redo use Material Symbols' arrows |
| `793c447302d6` | 2026-11-26 | core | REFERENCE | fix(library): reopens where it was left, the brush in use in sight (#420) |
| `7d9e14940c4d` | 2026-11-26 | gpu/engine | REFERENCE | fix(brushes): a leaning pen widens the stroke past the brush's max size, up to its size limit |
| `a124ece14497` | 2026-11-26 | gpu/engine | REFERENCE | perf(library): brush previews kept on disk between runs, sample strokes in bounded memory |
| `bdd75cd41a24` | 2026-11-26 | gpu/engine | REFERENCE | fix(gpu): repaint deferred brush stamps as they render (#407) |
| `f74d141bb29e` | 2026-11-26 | gpu/engine | BACKPORT | fix(gpu): heavy brushes and long sessions level off in memory (#416) |
| `f9b5234778e7` | 2026-11-26 | gpu/engine | REFERENCE | fix(brushes): thousands of imported brushes keep their pictures in files, not memory (#415) |
| `fbdddbb0b1f0` | 2026-11-26 | gpu/engine | REFERENCE | fix(gpu): a canvas Vulkan can't make opens on OpenGL ES, and a poll race no longer stops the renderer (#412) |
| `bb301494a925` | 2026-11-27 | core | REFERENCE | feat(scroll): share kinetic scrolling across platforms (#426) |
| `03eeb0950e49` | 2026-11-28 | core | BRING | fix(layers): changes made before the canvas shows are kept (#414) |
| `063ca7feed47` | 2026-11-28 | gpu/engine | REFERENCE | perf: cheaper brush stamps and faster parked layers |
| `171f799b41c0` | 2026-11-28 | gpu/engine | REFERENCE | fix(ui): the hover cursor fades in, a hidden background shows the canvas edge, side sliders jump to a touch |
| `20f1154f5044` | 2026-11-28 | gpu/engine | REFERENCE | test(quickshape): a line snapped with a wet dual brush and drawn after shows no black frames |
| `50ea50bf6d41` | 2026-11-28 | plugins-v2/store | SKIP | feat(plugins): Smooth when zoomed in View tools |
| `5652dfe12b4c` | 2026-11-28 | core | REFERENCE | fix(library): brushes move between sets again, the list scrolls at its edges while dragging |
| `56c07d474732` | 2026-11-28 | gpu/engine | REFERENCE | fix(layers): dragging a layer's opacity no longer runs the graphics out of memory (#442) |
| `5a0bdefe9ebe` | 2026-11-28 | gpu/engine | REFERENCE | perf(brushes): keep wet paint responsive while drawing and editing shapes (#431) |
| `61ea81d01e64` | 2026-11-28 | gpu/engine | REFERENCE | fix(brushes): outline brushes join where strokes cross, the rim only on clear layer (#432) |
| `741b1d4a893d` | 2026-11-28 | core | REFERENCE | feat(log): slow frames say the canvas size, the brush and the zoom |
| `77db7ad6371f` | 2026-11-28 | core | REFERENCE | test(guide): a new layer starts without Drawing Assist (#331) |
| `a67ce3731ca6` | 2026-11-28 | gpu/engine | BACKPORT | fix(export): exports stop on Cancel and give up instead of hanging, saves are written whole (#419) |
| `a686fd2c3300` | 2026-11-28 | tools/build | LATER | feat(icons): undo and redo use our own arrow |
| `b0ec80ebfac0` | 2026-11-28 | gpu/engine | REFERENCE | fix(core): touches, undo and QuickShape no longer stall while a heavy stroke is still being laid |
| `b4aa25c431f2` | 2026-11-28 | core | REFERENCE | fix(selection): undo takes back an open lasso a step at a time (#310) |
| `c81d656cb57f` | 2026-11-28 | gpu/engine | REFERENCE | fix(brushes): stock tips fade over their rims, grains and papers get sharp big pictures, made faster |
| `e4d902f8a22c` | 2026-11-28 | gpu/engine | REFERENCE | test(gpu): wet and rule-laid strokes through brush images come out the same each time |
| `ea51ed93992b` | 2026-11-28 | core | BACKPORT | fix(pen): a button held to erase erases while held and does its action when pressed (#432) |
| `082ef4b83150` | 2026-11-29 | core | REFERENCE | test(brushes): solid stock brushes stay solid with smooth edges |
| `11616c814a23` | 2026-11-29 | core | REFERENCE | fix(studio): brush settings no longer lag or freeze the app (#438) |
| `20b8c11a90d0` | 2026-11-29 | gpu/engine | REFERENCE | fix(gpu): the drawing pad wet paint stays within the GPU limits (#435) |
| `22e7b6995679` | 2026-11-29 | core | BACKPORT | fix(touch): two-finger undo works right after the pen and never sticks (#461) |
| `33f37d3c9d4a` | 2026-11-29 | gpu/engine | REFERENCE | fix(brushes): Krita brushes and eraser keep up with the pen under the stabiliser |
| `39d5b5bc6138` | 2026-11-29 | gpu/engine | REFERENCE | fix(liquify): Liquify works on phones whose OpenGL reads full floats back as nothing (#444) |
| `3da3d9b19b88` | 2026-11-29 | gpu/engine | REFERENCE | fix(gpu): vector layers no longer crash Adreno phones |
| `48652a0800d4` | 2026-11-29 | plugins-v2/store | SKIP | fix(plugins): vector layer transforms move only the strokes they show (#451) |
| `4a2dcbf43d5d` | 2026-11-29 | ios-only | SKIP | fix(ios): imports work on sideloaded iPads and say why when they fail |
| `58d9c0b729cf` | 2026-11-29 | plugins-v2/store | SKIP | fix(plugins): Storage folder renames files instead of making copies (#441) |
| `5a10d53aebf2` | 2026-11-29 | gpu/engine | REFERENCE | fix(gpu): watercolour brushes no longer flicker on big canvases |
| `6208ec82a2e6` | 2026-11-29 | gpu/engine | REFERENCE | fix(gpu): recover from lost GPUs on Mali phones and retry a busy screen |
| `686d5ccadaf1` | 2026-11-29 | desktop-only | LATER | fix(desktop): a Mac tablet side button set to middle click only pans (#437) |
| `705032b0df99` | 2026-11-29 | core | REFERENCE | fix(library): swiped brushes show their buttons only where they slid |
| `7414a95ac318` | 2026-11-29 | android-only | BRING | fix(android): a pen side button sent as a stylus key works as the pen button (#440) |
| `78781130367b` | 2026-11-29 | android-only | BRING | fix(layers): a dragged layer row stays under the finger (#452) |
| `7a66215e60cb` | 2026-11-29 | core | BACKPORT | fix(animation): timeline pictures show on open and playback keeps its beat (#445) |
| `8f1ff135d491` | 2026-11-29 | gpu/engine | REFERENCE | fix(gpu): big layered PSDs no longer lag while drawing |
| `9456996bc34b` | 2026-11-29 | gpu/engine | REFERENCE | fix(liquify): undoing Liquify shows the layer exactly again on Adreno |
| `982441e13ddc` | 2026-11-29 | core | BRING | fix(touch): hover touch takes a finger as the S Pen leaves |
| `bb360b24f5a0` | 2026-11-29 | core | BACKPORT | fix(core): empty layers save as bytes, not kilobytes |
| `c19a8791ec4c` | 2026-11-29 | core | REFERENCE | test(brushes): lettering brushes reach the pen (#459) |
| `c7031d011ef9` | 2026-11-29 | gpu/engine | REFERENCE | fix(gpu): the brush panel no longer freezes older tablets, and the log names a stall (#448) |
| `e56bbeef64d1` | 2026-11-29 | core | REFERENCE | fix(quickshape): hold to snap works at the default delay |
| `18e3c2899490` | 2026-11-30 | core | REFERENCE | fix(studio): the drawing pad keeps drawing as brush settings change (#470) |
| `271ee5866b02` | 2026-11-30 | desktop-only | BRING | fix(desktop): Wayland pens draw quick taps, end a stroke when unplugged, and pucks draw at full pressure |
| `32e625265e2f` | 2026-11-30 | core | REFERENCE | fix(core): the Recent brushes open without waiting for a frame |
| `4430bb96ecad` | 2026-11-30 | gpu/engine | REFERENCE | fix(gpu): heavy brushes no longer freeze slow tablets drawing with OpenGL |
| `4650cb76bd25` | 2026-11-30 | gpu/engine | REFERENCE | fix(gpu): no more crash opening artworks on Mali phones (Pixel 8), and the start record names the shader |
| `4bd8947de061` | 2026-11-30 | gpu/engine | REFERENCE | test: layers through a transform (#476), light pen pressure on stock inks (#471) |
| `4cfee9ae0461` | 2026-11-30 | gpu/engine | REFERENCE | fix(gpu): strokes on GPUs without compute passes come out right on Adreno |
| `5783eec0d81b` | 2026-11-30 | desktop-only | BRING | fix(desktop): tablet pens such as XP-Pen tap undo and redo reliably, and Space panning survives repeated keys |
| `676972b27f1d` | 2026-11-30 | core | REFERENCE | fix(quickmenu): hold the middle or a button, and flick to a button with the opening touch |
| `7f4daa3e8ee6` | 2026-11-30 | gpu/engine | REFERENCE | fix(brushes): brush scaling relative to the screen keeps brush sizes in screen points (#435) |
| `80906597a0a3` | 2026-11-30 | gpu/engine | REFERENCE | feat(log): a slow frame tells its GPU wait, what it laid and how its brush lays |
| `9056e971a17b` | 2026-11-30 | gpu/engine | REFERENCE | fix(gpu): dual brushes keep memory in check on Mali tablets, and the log tells memory use |
| `972de5510261` | 2026-11-30 | gpu/engine | REFERENCE | fix(3d): 3D painting works where OpenGL reads float textures back as nothing (#444) |
| `ba24b16d87a3` | 2026-11-30 | gpu/engine | REFERENCE | fix: a curve snapped as a circle stays its stroke's circle, and automatic selection tells colours apart better (#480) |
| `cd54cf76f129` | 2026-11-30 | android-only | BACKPORT | fix(android): bars and buttons keep clear of the camera cutout (#468) |
| `cecd3aa8514e` | 2026-11-30 | core | REFERENCE | fix(fill): lasso fill works on vector layers too (#481) |
| `d4574a8b603c` | 2026-11-30 | gpu/engine | REFERENCE | fix(core): tablets no longer heat up redrawing while undo history is packed |
| `f4624727d1a0` | 2026-11-30 | core | BACKPORT | fix(layers): dragging layers no longer groups them by accident or flickers, and a group of every layer can be deleted |
| `fa91fa9e3f21` | 2026-11-30 | gpu/engine | REFERENCE | fix(quickshape): a snapped shape no longer leaves the freehand stroke, and a failed save says why |
| `03f55e11a643` | 2026-12-01 | desktop-only | LATER | fix(desktop): the brush outline is drawn under the bars |
| `05c2546d03c6` | 2026-12-01 | plugins-v2/store | SKIP | fix(quickshape): a finger tap switches a held shape, curves close only where they meet their start, and a snapped stroke keeps its stamps' randomness |
| `187d1bae766d` | 2026-12-01 | core | REFERENCE | feat(colours): a double-tap on the colour disc snaps to nine places 45 degrees apart |
| `1c2255738b2b` | 2026-12-01 | gpu/engine | REFERENCE | fix(brushes): blank, missing or unreadable grains paint as a white grain, stock brushes included |
| `227e6da8890b` | 2026-12-01 | gpu/engine | REFERENCE | fix: reopened layers no longer show stale pictures on Intel GPUs, and a save checks each layer file it writes (#485) |
| `242af77aa6bb` | 2026-12-01 | desktop-only | BACKPORT | fix(desktop): a tablet driver's crash turns WinTab off in that build only, not in every later build of its version |
| `2c00f8829a46` | 2026-12-01 | gpu/engine | REFERENCE | fix(gpu): strokes no longer trail far behind on slow tablets drawing with OpenGL, and the app never waits on a slow GPU's backlog |
| `2eae98fb7f00` | 2026-12-01 | core | REFERENCE | fix(layers): a slight swipe opens a layer's buttons and any swipe back shuts them |
| `62e14336a162` | 2026-12-01 | core | BACKPORT | fix(touch): three-finger scrubs and swipes clear and copy as they should, a pinch never flashes the brush outline, and a pen's eraser switch shows in the top bar |
| `8853c13421f4` | 2026-12-01 | core | BACKPORT | feat(adjustments): hold Preview to compare the layer before and after (#477) |
| `92762ac2528d` | 2026-12-01 | gpu/engine | REFERENCE | fix(gpu): dual-brush strokes keep the composite caches on artworks of more layers than fit |
| `94f9e25c8ccd` | 2026-12-01 | gpu/engine | REFERENCE | fix(adjustments): adjustments painted on start where their strokes show and share one mask, Preview holds through undo, and the iPad menu fits its rows |
| `9b23e8d8ce22` | 2026-12-01 | gpu/engine | REFERENCE | fix(layers): choosing a layer keeps the composite caches and brings back only layers that show (#484) |
| `a916541b951f` | 2026-12-01 | gpu/engine | REFERENCE | fix(brushes): noise turbulence swirls the noise at one octave too, and squashed brush shapes keep thin strands whole |
| `ab8255d58c47` | 2026-12-01 | core | REFERENCE | feat(quickshape): a drag anywhere in Edit Shape moves the shape (#479) |
| `ab931f6408d8` | 2026-12-01 | core | REFERENCE | test(liquify): a finger's push on a phone with a PowerVR's OpenGL ES moves the paint as on a full GPU (#486) |
| `ce1720382c45` | 2026-12-01 | core | REFERENCE | fix(studio): a wide window held upright lists the studio's pages by name |
| `dad4c4e19c7f` | 2026-12-01 | gpu/engine | REFERENCE | feat(log): the log tells the last actions, odd strokes, the drawing's pace, memory warnings, freezes and the device's states, and names the build's commit |
| `f610d0ce9ace` | 2026-12-01 | gpu/engine | REFERENCE | fix(quickshape): ellipse and circle handles keep the opposite end fixed, and loops past one turn snap to ellipses (#475) |
| `f8f71dee0e9e` | 2026-12-01 | core | BACKPORT | fix(gallery): whole artworks left with an import note are kept, and artworks it can't read are kept, listed and told once |
| `faa68c4e299d` | 2026-12-01 | core | REFERENCE | fix(selection): the lasso follows the hovering pen, undo opens a closed lasso again, deleting a selection is its own step, and holding Selection reloads the last one |
| `4aa1e4407d44` | 2026-12-02 | android-only | BACKPORT | fix(android): pen tablets that give their pen as a finger (Huion, Gaomon, UGEE, XP-Pen) paint as the pen |
| `528f881ea22e` | 2026-12-02 | core | BACKPORT | fix(touch): the brush outline follows the pen while a heavy frame still holds the canvas (#490) |
| `653c2a946985` | 2026-12-02 | gpu/engine | REFERENCE | fix(gpu): a fast stroke reaches the pen again on desktop GPUs, so brushes with smoothing no longer trail far behind |
| `7d1a8ba6a90c` | 2026-12-02 | gpu/engine | REFERENCE | fix(gpu): Mali GPUs whose Vulkan driver loses the device as a canvas opens start on OpenGL ES without trying Vulkan |
| `cba5420dcf65` | 2026-12-02 | core | BACKPORT | fix(crop): snapping in Crop and Resize reaches 25 points, takes the frame's middle and the picture's sides, and shows its guides (#488) |
| `dc8ac76d8cde` | 2026-12-02 | gpu/engine | REFERENCE | fix(gpu): the size and opacity sliders are sharp behind their glass (#489) |
| `fe12e102ad54` | 2026-12-02 | gpu/engine | BACKPORT | fix(core): the layers' GPU memory comes down after a run ended for its memory, and back up after runs that end well |
| `0efaf4444737` | 2026-12-03 | core | SKIP | Improve brush rendering and ship full-resolution stock artwork (#309) |
| `2092a8f993ae` | 2026-12-03 | core | REFERENCE | fix(interface): Undo and Redo repeat while held, and Automatic Full Screen hides the bars while a stroke is laid |
| `26f25a7172da` | 2026-12-03 | core | REFERENCE | fix(layers): layers brought in from another artwork fit its whole canvas and show the import card (#494) |
| `270036489aad` | 2026-12-03 | core | REFERENCE | feat(timelapse): exports open with the finished artwork dissolving into the first frame, and 30 seconds ease over the recording (#493) |
| `28ad2260727f` | 2026-12-03 | android-only | LATER | test(layers): a row swiped part way never shows its buttons under its letter and box (#497) |
| `2c19596b4cb2` | 2026-12-03 | core | REFERENCE | feat(brushes): a changed brush that came with the app offers Reset in the library |
| `2ff298999bbc` | 2026-12-03 | plugins-v2/store | FEATURE | feat(plugins): version 2 plugins with an SDK, their own commands, Restricted mode and safe mode |
| `41b926717ebd` | 2026-12-03 | gpu/engine | FEATURE | feat(textures): stock grain stand-ins drawn from their measured spectra and marks |
| `432412e62dfa` | 2026-12-03 | core | REFERENCE | fix: a freehand selection's dashed path goes once Add or Remove joins it, and Crop & Resize turns and moves the picture under its frame (#492) |
| `43df6d509a05` | 2026-12-03 | core | REFERENCE | fix(studio): the brush studio's Preview card follows the brush being edited again |
| `66fe6145b04f` | 2026-12-03 | core | BACKPORT | feat(gallery): each artwork keeps an earlier version to restore, and deletes on the desktop go to the system's trash (discord) |
| `6eb780dcfe4a` | 2026-12-03 | core | REFERENCE | fix(gpu): a crash in Vulkan's start-up sends only that build to OpenGL ES, and each later build tries Vulkan again (discord) |
| `712d390f0b34` | 2026-12-03 | gpu/engine | BACKPORT | fix(gpu): every computer's GPU clears each new texture as it is made, so a cropped or reopened artwork never shows or saves stale memory (discord) |
| `7956808c0aa2` | 2026-12-03 | desktop-only | LATER | fix(desktop): full screen stays a window the desktop composes, so screenshots and dialogs show, and the log tells how it fits its screen (discord) |
| `7a77bb024822` | 2026-12-03 | core | REFERENCE | feat(gallery): the New canvas list's Clipboard row makes an artwork of the copied picture, and Custom Canvas starts from the last new canvas |
| `8df8fc4ffe12` | 2026-12-03 | core | REFERENCE | feat(colour): the colour disc pinches open over the hue ring for finer picking |
| `af54636afa8e` | 2026-12-03 | gpu/engine | REFERENCE | fix(brushes): a round tip drawn by its formula softens its edge as a picture does, so lines aren't stair-stepped zoomed in (#498) |
| `b186215b67e0` | 2026-12-03 | desktop-only | LATER | fix(desktop): videos under 256 pixels a side are made by the processor's encoder |
| `b3e89d1e9bac` | 2026-12-03 | gpu/engine | REFERENCE | fix(text): opening Edit style never stops the app over a style name it doesn't find, nor do text calls over any numbers (#491) |
| `bcb512d4e390` | 2026-12-03 | plugins-v2/store | FEATURE | feat(plugins): bundled plugins load as imported ones, trusted by their files' content, with version 2 doors, held app values and cards |
| `cc77cb88d2ad` | 2026-12-03 | core | REFERENCE | fix(clipboard): a paste lands ready to move and fills an empty current layer, and pictures brought in are named Inserted Image |
| `d42f63217be6` | 2026-12-03 | gpu/engine | REFERENCE | fix(gpu): wet and dry paint come out right on an Adreno's OpenGL ES, and smudges no longer hold the frame on OpenGL |
| `debe62cca5d2` | 2026-12-03 | docs/release/assets | SKIP | docs: links to the project's new home, bearcraft-studios |
| `e7c0d519d8f2` | 2026-12-03 | core | REFERENCE | test(core): brush tests follow the stock brushes' recreated pictures and make their quick looks as the release does |
| `f7e9ff47cd1c` | 2026-12-03 | core | REFERENCE | fix(text): a stroke on a text layer offers Edit Text beside Rasterize |
| `fad2884c3c12` | 2026-12-03 | core | REFERENCE | test(timelapse): measure what a frame costs to keep at each video size |
| `15b662a980c2` | 2026-12-04 | docs/release/assets | SKIP | ci: the Mac disk image is made big enough for the app, as hdiutil's own guess falls short of a large one |
| `1aa78dce4c57` | 2026-12-04 | gpu/engine | REFERENCE | perf: playing between a background and a foreground frame keeps their composite, motion and perspective blur are drawn smaller while dragged, and layer thumbnails kept with the artwork show before its canvas is made |
| `1b54e5df5731` | 2026-12-04 | plugins-v2/store | SKIP | chore: the Releases link, installer, packages and docs point to the project's new home |
| `23a31e572af1` | 2026-12-04 | android-only | LATER | fix(android): Save to Gallery and Save to device work from share sheets that drop the app's own list of files (#507) |
| `2e345ef663d1` | 2026-12-04 | plugins-v2/store | SKIP | fix(plugins): Restricted mode turns off again, as a plugin the app comes with kept from an earlier build is its own again and the Plugins page's alerts show over the screen (discord) |
| `35a9b0310d00` | 2026-12-04 | gpu/engine | REFERENCE | feat(log): stroke lines, slow frames naming filters, plugin calls and the device's heat, the run's worst moments, and the last 30 actions in crash text |
| `3b7259a053ee` | 2026-12-04 | core | REFERENCE | fix(quickshape): a dual brush's shape stays shown while it is resized with the pen down (discord) |
| `3f4812cac9b8` | 2026-12-04 | plugins-v2/store | SKIP | feat(plugins): the brush files plugin takes brush libraries and is named ProCraft brushes, and the storage folder plugin speaks of projects and exports in ToonCraft |
| `42cc062df07c` | 2026-12-04 | plugins-v2/store | FEATURE | fix(plugins): a version 2 plugin reads as idle only once its posted work is done, and wasmi 2.0.5 stops one growing its memory too far |
| `543442d0897b` | 2026-12-04 | desktop-only | LATER | perf(desktop): on screens that queue frames, frames begin a refresh apart and ask for their picture before taking input (discord) |
| `6998bd6a93ff` | 2026-12-04 | plugins-v2/store | SKIP | feat(plugins): a brush engine plugin that draws .brush and .brushset brushes with the app's own engine, for the other apps |
| `6fd87778fce8` | 2026-12-04 | core | REFERENCE | perf(touch): pen events only queue their samples while a stroke is open and each frame takes them, so a fast pen no longer waits on the frames (#499) |
| `737926a8b876` | 2026-12-04 | core | REFERENCE | fix(brushes): brushes from a set written without previews show their stroke in the library (discord) |
| `7ab3c57be48c` | 2026-12-04 | core | REFERENCE | fix(memory): a lost GPU device lowers the layers' memory ceiling, so the artwork reopens holding fewer on the GPU (#500) |
| `840ad6d9ad6a` | 2026-12-04 | plugins-v2/store | FEATURE | fix(plugins): a plugin's code compiles on a thread of its own, so turning a plugin or feature on never holds the interface, and the shared host keeps what it compiled |
| `8b10e9cfa51e` | 2026-12-04 | plugins-v2/store | FEATURE | feat(plugins): version 2 plugins get brush engines behind a door, events, utilities, a brush's data and their cards' folders, and door copies keep their settings |
| `8d0846df3282` | 2026-12-04 | core | REFERENCE | test(quickshape): a circle's handles dragged with dry, wet, glaze and in-place brushes never show a black frame or a NaN |
| `9d1d4f1dcc1c` | 2026-12-04 | plugins-v2/store | FEATURE | feat(plugins): the Storage folder plugin on version 2, one file for every app, with documents, folder notes and events |
| `a3840c2a10d4` | 2026-12-04 | gpu/engine | REFERENCE | perf(engine): a stroke's look-ahead copy shares its history, so a frame costs the same after 100,000 samples as after 1,000, and a test counts the stamps Highpoint lays each frame |
| `c2718a9658cd` | 2026-12-04 | plugins-v2/store | SKIP | feat(plugins): plugins run on the shared plugin host, compiled with Cranelift on 64-bit Android and the desktop and interpreted elsewhere |
| `cfb7cdcc9996` | 2026-12-04 | docs/release/assets | SKIP | ci: Apple clippy on a macOS runner, the Mac build's C part made with Apple's compiler |
| `e6f7319f2454` | 2026-12-04 | gpu/engine | REFERENCE | fix(guides): the grid size goes from a pixel to a pixel short of the canvas's longer side (#501) |
| `f489bcaea7eb` | 2026-12-04 | plugins-v2/store | FEATURE | feat(plugins): Krita brushes on version 2, one .craft-plugin file for every app |
| `0c07f7f15a25` | 2026-12-05 | core | REFERENCE | fix(core): an undo or redo with nothing left names no step, so its notice no longer repeats the last one (discord) |
| `2a9cd590ee8a` | 2026-12-05 | ios-only | SKIP | fix(ios): the screen captures reach the plugin file endings again, so the iPad app builds |
| `2ae51344f1e5` | 2026-12-05 | core | REFERENCE | fix: the brush cursor's light edge runs only outside its line, one line on dark paint (#520) |
| `2daf9fddf2f9` | 2026-12-05 | core | REFERENCE | fix(brush-studio): the pad keeps its strokes through late samples, lets go only of its own window and follows its window's size after a rotation (#515) |
| `322246708dbc` | 2026-12-05 | android-only | BACKPORT | fix(interface): Undo held to the start of the history stops repeating instead of undoing every new stroke |
| `465fc5362f08` | 2026-12-05 | core | REFERENCE | fix(brushes): refuse to combine brushes the app comes with until they are duplicated |
| `54383b4d22ff` | 2026-12-05 | gpu/engine | REFERENCE | feat(log): a slow frame tells the most work its tips were given, and a lost GPU what the last frame gave it |
| `59f01d78d8a7` | 2026-12-05 | core | REFERENCE | feat(brush-studio): the Source Library shows the recreated textures (#509) |
| `5ce9a0e8c72f` | 2026-12-05 | gpu/engine | REFERENCE | test(brushes): a wet dual brush's second put together apart gives its stamps' uniforms first on OpenGL |
| `5d20468edb37` | 2026-12-05 | core | REFERENCE | ci: nightly pre-releases tagged v<version>-nightly.<date>.<n>, drafted beside full releases |
| `991290d66778` | 2026-12-05 | desktop-only | LATER | fix(desktop): the hovering brush cursor is the system's own pointer, following it whatever a frame does (#490) |
| `bc711b8a8f8f` | 2026-12-05 | gpu/engine | REFERENCE | feat(log): each canvas tells once how it is composited, on which API and GPU, and whether texture copies are drawn |
| `c70e7ca92ccf` | 2026-12-05 | desktop-only | BACKPORT | fix(desktop): a new build or GPU driver tries the first graphics backend again once, instead of keeping a fallback for good |
| `d0deeb149efc` | 2026-12-05 | docs/release/assets | SKIP | ci: a nightly's notes open with what an in-development build is, its commit, and that it is not stable |
| `e2450d559a71` | 2026-12-05 | docs/release/assets | SKIP | docs: the Discord links open the rules channel |
| `eb917c7fd5c2` | 2026-12-05 | gpu/engine | REFERENCE | perf(brushes): glazes on OpenGL write their parts into textures copied on the GPU, and still glaze, dual and in-place tips stay drawn, with timing tests (discord) |
| `ec62857a4887` | 2026-12-05 | pocket | SKIP | feat(pocket): the ProCraft Pocket phone app, its interface library and the core as an Android library, built only with -Pprocraft.pocket=true |
| `27e836b6bd9d` | 2026-12-06 | gpu/engine | BACKPORT | feat(transform): keep paint moved off the canvas (#525) |
| `5a16b3cb1760` | 2026-12-06 | gpu/engine | REFERENCE | fix(selection): undoing a lasso while Color Fill shows it takes the colour off the canvas (discord) |
| `892cd3ee339b` | 2026-12-06 | core | REFERENCE | feat(desktop): Share log in Help writes both runs' logs into one file to send |
| `98ff812a3c4a` | 2026-12-06 | android-only | BACKPORT | fix(canvas): a swipe the system takes for navigation leaves no stroke (discord) |
| `9939c7f0f8b3` | 2026-12-06 | gpu/engine | BACKPORT | feat(transform): paint moved off the canvas kept only with its new setting on, in a format older versions open (#525) |
| `b0b4bed2ad03` | 2026-12-06 | gpu/engine | BACKPORT | feat(projects): save undo and redo with ProCraft projects, the history in its own file kept on the device (#523) |
| `0a0234436a59` | 2026-12-07 | core | REFERENCE | fix(selection): an automatic selection's threshold drag shows one look, no longer flashing, and its fill goes when undone (discord) |
| `121ebeb6210d` | 2026-12-07 | core | REFERENCE | feat(log): closing the brush library logs what its sample strokes held, and a test keeps the heap and GPU memory flat over three scrolls (#526) |
| `177cee469368` | 2026-12-07 | core | REFERENCE | perf: fill brush library rows three at a time and keep them across artworks (#538) |
| `378f34c41308` | 2026-12-07 | core | REFERENCE | perf: lay a just-opened vector layer again only where a cut reaches (#537) |
| `53ab58ecd70e` | 2026-12-07 | gpu/engine | REFERENCE | fix(adjustments): noise shows at its largest scales, grows to the full amount when mixed in and comes out the same on every GPU (#531) |
| `7d6c8c290181` | 2026-12-07 | core | REFERENCE | fix(layers): a layer left just past the gap no longer groups with the row beside it (#533) |
| `96f978f4d86c` | 2026-12-07 | plugins-v2/store | FEATURE | feat(plugins): the app's commands and methods, more events, folders from the system's picker, the network as a permission, drawn and web panels, background jobs and GPU compute |
| `ba3677ae67ae` | 2026-12-07 | core | REFERENCE | test(core): one stroke of a big brought-in shape at the greatest size lays only paint and undoes bit for bit |
| `bcd4cee7d5a6` | 2026-12-07 | android-only | LATER | perf: list the gallery before letting the closed canvas go (#539) |
| `c39a5b82e944` | 2026-12-07 | android-only | BRING | fix(adjustments): Curves' Alpha chooses Alpha on Android, not Blue (discord) |
| `db39fd1ed3db` | 2026-12-07 | core | REFERENCE | fix(layers): a two-finger tap on the canvas no longer takes a layer's opacity on the iPad, the panel taking only fingers on its shown rows (discord) |
| `e6fd3d8cab0a` | 2026-12-07 | ios-only | SKIP | fix(ios): a tool's key ends Liquify, an adjustment or a transform, keeping what it made, and picks the tool (discord) |
| `0547b85fe81a` | 2026-12-08 | tools/build | LATER | docs: ProCraft Pocket beside ProCraft at the top of the README, its icon the same brush on white |
| `0cb11fac8f67` | 2026-12-08 | gpu/engine | FEATURE | feat(brushes): ibisPaint brushes come in from a picture of their QR code |
| `0e3001475143` | 2026-12-08 | tools/build | LATER | docs: ProCraft Pocket's icon on a cream tile |
| `23aceff6c9c1` | 2026-12-08 | core | REFERENCE | fix(ui): the kinds not chosen under QuickShape's and an adjustment's bar show in the light interface |
| `33f481ade3db` | 2026-12-08 | docs/release/assets | SKIP | docs: ProCraft Pocket's line is just its name |
| `3a1e5f1057b1` | 2026-12-08 | pocket | SKIP | feat(pocket): adjustment bars and cards, the brush studio's pressure curve, sources, dual brush and measured pages, a curves histogram, PSD import, and new palettes on top |
| `3dac7a08b339` | 2026-12-08 | gpu/engine | REFERENCE | fix(brushes): texture brushes' big pictures decoded side by side only as many as fit in memory (#548) |
| `41e10dedb0c2` | 2026-12-08 | android-only | LATER | fix(brushes): a waiting brush file that closed the app as it was read is let go, not read again at every canvas (#548) |
| `5516b43e35d9` | 2026-12-08 | docs/release/assets | SKIP | docs: ProCraft Pocket's name centred on its icon |
| `5563b28cf8ff` | 2026-12-08 | tools/build | LATER | docs: ProCraft Pocket as a small line under the download notes, its tile grey |
| `5db25ff86d60` | 2026-12-08 | gpu/engine | REFERENCE | perf(gpu): the zoomed-out canvas takes 16 taps at most, written out, through a display pipeline picked for the zoom (#545) |
| `61f31838c4d8` | 2026-12-08 | gpu/engine | REFERENCE | fix(gpu): the zoomed-out canvas averages the pixels under each screen pixel by the view, without derivatives, through a colour table too (#545) |
| `64ebd8a65397` | 2026-12-08 | gpu/engine | REFERENCE | fix(gpu): downsample zoomed-out canvas display to avoid aliasing (#545) |
| `6805b8fbfab1` | 2026-12-08 | core | REFERENCE | fix(ui): a side slider's panel fades away when a drag is let go (#546) |
| `75a5fe0c42fe` | 2026-12-08 | gpu/engine | REFERENCE | test(gpu): the two kept-pipeline tests run one at a time, so one's lost device no longer stops the other keeping its cache |
| `88184f5af2a8` | 2026-12-08 | pocket | SKIP | feat(pocket): Canvas information, Crop & Resize, the drawing guide, Animation and Page Assist, the Reference window, time-lapse and the custom canvas editor |
| `91f3684b27a7` | 2026-12-08 | pocket | SKIP | feat(pocket): palettes, and more for layers and the gallery: swipes, multi-select, groups, import and share |
| `925eb0f08c5e` | 2026-12-08 | core | REFERENCE | fix(timelapse): time-lapse pictures go into a video every 300 frames as the artwork stays open, and what Share and the exports leave in the cache goes after a day (#543) |
| `a4e85029f4e0` | 2026-12-08 | tools/build | LATER | docs: ProCraft Pocket's icon beside its line, on a dark grey tile |
| `a59ba9849390` | 2026-12-08 | gpu/engine | REFERENCE | fix(canvas): a held line or shape is drawn again only along it, not in the whole rectangle about it (#540) (#541) |
| `a834cdd82c17` | 2026-12-08 | core | REFERENCE | fix(log): memory lines tell every canvas open and each canvas its own peak (discord) |
| `afe35d3430ef` | 2026-12-08 | gpu/engine | REFERENCE | fix(gpu): the canvas shows on a PowerVR B-Series phone, drawn without derivatives or a colour table it doesn't use (discord) |
| `b68bcd8339f8` | 2026-12-08 | tools/build | LATER | docs: ProCraft Pocket's brush in a black outline |
| `b87e46843b98` | 2026-12-08 | pocket | SKIP | feat(pocket): the transform box and its handles, Actions' Add rows, one layout rule for wider phones, and sheets clear of the nav buttons |
| `be984d3668f0` | 2026-12-08 | gpu/engine | REFERENCE | fix(gpu): a stroke's stamps go in pieces the GPU gets through in 50 ms, so a heavy brush on a slow built-in GPU no longer loses the device |
| `c03b650add2c` | 2026-12-08 | core | REFERENCE | fix(brush studio): draw the pad again on a second picture so it never shows half drawn and a stroke inks at once (#530) |
| `c927fd191782` | 2026-12-08 | gpu/engine | REFERENCE | fix(gpu): a render after a light one lays at least what the GPU was seen to keep up with, so a stroke no longer trails the pen with the GPU idle (#529) |
| `c9a867ae9ca0` | 2026-12-08 | tools/build | LATER | docs: ProCraft Pocket's icon on a dark cream tile |
| `caa9ac30ac8a` | 2026-12-08 | gpu/engine | REFERENCE | fix(gpu): copies between textures and buffers start at multiples of 512 bytes, so Direct3D 12 on a GPU with full memory can't stop the app |
| `cd517c6e3a06` | 2026-12-08 | tools/build | LATER | docs: ProCraft Pocket's icon on a darker cream tile |
| `d431cba0ef7c` | 2026-12-08 | core | REFERENCE | fix(adjustments): undo with a filter open takes back its last step and keeps it open, and redo makes the step again (discord) |
| `e957563ea797` | 2026-12-08 | core | REFERENCE | feat(log): tell what wgpu's allocator holds on the GPU every five minutes |
| `ff75034aaf62` | 2026-12-08 | pocket | SKIP | feat(pocket): light and dark themes, the canvas's tools and side sliders, the gallery, the brush library and studio, the colour and layers panels, adjustments and Actions |
| `131e04dd05cc` | 2026-12-09 | tools/build | LATER | feat(icon): ProCraft's brush gets the same black outline as Pocket's |
| `1a5e2b5c4a06` | 2026-12-09 | gpu/engine | REFERENCE | fix(gpu): a canvas whose display draws nothing on Vulkan is shown on OpenGL ES, its display checked before it first shows (discord) |
| `2af820039626` | 2026-12-09 | android-only | LATER | chore(android): test builds are named ProCraft Debug on the launcher |
| `48694cb6baa5` | 2026-12-09 | plugins-v2/store | FEATURE | feat(plugins): a QR code brushes plugin, bundled and switched off, with a studio of its own |
| `553066f78b92` | 2026-12-09 | core | REFERENCE | test(gpu): watercolour strokes on a modelled Adreno 619 never hold the canvas for the GPU (discord) |
| `7c28e1bb70fd` | 2026-12-09 | core | REFERENCE | fix(guide): Symmetry shown in the guide editor turns Drawing Assist on for the current layer at Done (discord) |
| `cb47990f5b50` | 2026-12-09 | gpu/engine | REFERENCE | fix: an onion skin's colour takes its frame's place, and a canvas-fixed grain is shared at its own tile |
| `d632cba93442` | 2026-12-09 | android-only | LATER | fix(brush studio): a slider's keypad opens left of its value where the window has no room on the right (#552) |
| `dc8b1423dbbf` | 2026-12-09 | core | REFERENCE | test(open): the opening memory tests' layers painted as clippy asks (#551) |
| `e83d307574df` | 2026-12-09 | core | REFERENCE | fix(open): a big artwork opens within the memory free, its canvas made once when saved or left as it opens (#551) |
| `eb06b0f2dfad` | 2026-12-09 | core | REFERENCE | test(brushes): wet and glazing stock brushes shared and brought back keep their settings (#553) |
| `12ed3f596827` | 2026-12-10 | core | REFERENCE | fix(brush studio): a slider dragged with strokes on the drawing pad no longer freezes the screen, the pad drawn again in short pieces of GPU work, and each step recomposes only its own control |
| `1ac9ac11d5ed` | 2026-12-10 | core | REFERENCE | fix(core): the gallery takes away the folders new canvases left before their first save, and only those |
| `77d8405187be` | 2026-12-10 | android-only | LATER | fix(brushes): a brush slides only when the finger goes 10 points sideways before 10 up or down, so a slanted scroll moves the list (discord) |
| `7fbdd2c06bed` | 2026-12-10 | gpu/engine | REFERENCE | fix(gpu): prevent canvas flicker on Adreno D3D12 (#555) |
| `885fdfaa2773` | 2026-12-10 | gpu/engine | REFERENCE | test(engine): a plugin brush engine is handed the path stabilisation holds back at the lift a sample (4.2 ms) apart, so a timed end tapers over its last 55 px, not all 600 (discord) |
| `d27faf2add4f` | 2026-12-10 | gpu/engine | REFERENCE | fix(core): a dual brush's stroke holds back what its end taper changes, so its end lays only the rest: held 3271 to 0 ms and 156% to 56% of its work after the lift on a slow GPU, 101% to 3-4% on a fast one, bit-identical; an end taper that neither thins nor fades holds nothing, its tip no longer laying 4.8 times the stamps; and what it holds stays laid in its tip from frame to frame, a thinning end's stroke laying 1.06 times the stamps of one not held, not 1.74, its tips half, its GPU time on a tablet 1.38 times, not 2.02 (#554) |
| `ef3175915f64` | 2026-12-10 | android-only | LATER | fix(lists): layer, 3D mesh, canvas preset, kept selection, QuickMenu and private action rows slide only when the finger goes 10 points sideways before 10 up or down, so a slanted scroll moves the list |
| `04c2caf7f398` | 2026-12-11 | core | REFERENCE | test(quickshape): a circle made by a second finger stays a circle however the stroke and the finger lift (#559) |
| `11e530b99d9f` | 2026-12-11 | pocket | LATER | fix: a tap or stroke on a text layer edits the text it lifts on (the top text shown there when not the current layer's) and asks to rasterize only off all text, as it lifts (discord) |
| `148ba90f5f47` | 2026-12-11 | gpu/engine | REFERENCE | feat(gpu): draw the brush cursor's outline over the canvas, each pixel one less the square of what it crosses |
| `19825e0dab35` | 2026-12-11 | plugins-v2/store | SKIP | fix(plugins): QR code brushes from older app versions keep the start and end duration set in their studio (discord) |
| `29bb5dffe256` | 2026-12-11 | pocket | SKIP | feat(pocket): QuickMenu's Set Action runs Actual size, Alpha Lock, Drawing Assist, Eyedropper, Fill layer, Layer opacity, the frames, Onion skin, Previous brush and color, QuickShape, Select layer contents and Solo by the shared core |
| `3c2d4fec68ee` | 2026-12-11 | pocket | SKIP | feat(pocket): ProCraft Pocket's text editor, time-lapse export, stacks, brush library cards, Transform and Warp pages, and measured screens |
| `45f6c7151c45` | 2026-12-11 | pocket | SKIP | ci: the nightly also ships ProCraft Pocket's APK |
| `52a49696af51` | 2026-12-11 | core | REFERENCE | feat(core): take the brush cursor's outline without waiting and draw it with the window's frames |
| `5f777186cca4` | 2026-12-11 | pocket | SKIP | feat: Prefs' Interface row (Pocket / Full) in both interfaces switches to the other |
| `67bd0bb48177` | 2026-12-11 | core | REFERENCE | merge: pull request #557 from lashmanRB/panel-scroll-fixes, its kept fixes in 70e959687 |
| `70e95968780b` | 2026-12-11 | android-only | LATER | fix(ui): a list let go at rest stops at once, library writes skip a canvas opened since, private rows slide by the current density (#557) |
| `8b8c1b85df5c` | 2026-12-11 | pocket | SKIP | feat(pocket): the brush cursor's line shows over any paint, drawn by the canvas's own frames |
| `8db4c042dd73` | 2026-12-11 | pocket | SKIP | build(android): ProCraft and ProCraft Pocket as two flavors of one app carrying both interfaces |
| `903f8890da92` | 2026-12-11 | core | REFERENCE | feat(core): settle the view to a share of its fitted size, and size new text for the view a settle goes to |
| `980940192766` | 2026-12-11 | pocket | SKIP | feat(pocket): QuickMenu's lists and Set Action, Back shutting what is open first, gradient and palette editing, and the measured dark screens |
| `98e721b63211` | 2026-12-11 | gpu/engine | REFERENCE | fix(core): the eyedropper and a layer's thumbnail wait for the GPU's backlog with the canvas let go |
| `9d7e57414fa6` | 2026-12-11 | gpu/engine | REFERENCE | fix(gpu): every stroke shader function leaves at its end, so Samsung Xclipse GPUs keep a brush's soft edges and grain (discord) |
| `a94ceddefca7` | 2026-12-11 | android-only | LATER | Fix panel scrolling and stylus taps |
| `c0b3689fed0f` | 2026-12-11 | gpu/engine | REFERENCE | fix(gpu): on OpenGL a device's smudge windows are checked before its pipelines are made, and one that loses them smudges in fragment passes or has them copied back (discord) |
| `c3a9f29fd8c4` | 2026-12-11 | android-only | LATER | build(android): the app takes the phone interface's own package only, not its stand-in for the app's log |
| `c40d1da63d55` | 2026-12-11 | core | REFERENCE | test(core): a time-lapse frame's wait for an ended stroke's end is bounded in frames, not time, and one taken as a held end is laid shows all of it (#554) |
| `c89ff832379d` | 2026-12-11 | pocket | SKIP | feat(pocket): Add text zooms the canvas out to 63% and stands the new box just above its top, as the phone does |
| `d1d09d0515d2` | 2026-12-11 | pocket | SKIP | feat(android): the app starts on the interface chosen, and a switch takes the open artwork along |
| `dd127893964b` | 2026-12-11 | core | REFERENCE | feat(core): the interface an app starts on (full or phone) kept in its folder, each build with its own default |
| `f538e3d6f41f` | 2026-12-11 | core | REFERENCE | fix: a tap on the modify button set to drawing assist turns the layer's drawing assist on or off and the button shows lit while it is on (discord) |
| `0d9c93d721f7` | 2026-12-12 | plugins-v2/store | SKIP | fix(plugins): QR code brushes without anti-aliasing sit on the pixel grid in whole-pixel sizes and keep their blur; long ends and positive speed settings timed as the app does |
| `16e6b40ee2c4` | 2026-12-12 | gpu/engine | REFERENCE | perf(gpu): the smudge window check on OpenGL makes one compute pipeline, reads back once and runs while the canvases' pipelines are made (discord) |
| `2840c68453da` | 2026-12-12 | pocket | SKIP | build(pocket): retire the stand-in phone app, the app's pocket flavor is ProCraft Pocket now |
| `3130ba6e426d` | 2026-12-12 | pocket | SKIP | refactor(android): the waiting brush files' folder and the plugin and brush file endings in a file both interfaces compile |
| `45e6a9af2a62` | 2026-12-12 | core | REFERENCE | build(android): the app's build script imports Properties for Pocket's version file; rustfmt the core's exports |
| `481824c10d34` | 2026-12-12 | plugins-v2/store | SKIP | fix(plugins): QR code brushes with anti-aliasing off draw hard pixel edges, never under a pixel thin (discord) |
| `53662dea6002` | 2026-12-12 | docs/release/assets | SKIP | docs(readme): the switch guide shows Full UI to Pocket UI only |
| `59a8a29a4f91` | 2026-12-12 | docs/release/assets | SKIP | docs(readme): drop the switching notice's text, the picture guide stays |
| `5a9f31e63f77` | 2026-12-12 | core | REFERENCE | test(core): a stroke begun while the pad is drawn again is held to when its first ink shows, not to how many frames the loop drew meanwhile (discord) |
| `5beab4866230` | 2026-12-12 | plugins-v2/store | SKIP | test(plugins): goldens follow the QR code brushes plugin 1.0.1 |
| `5cf5d88d1d69` | 2026-12-12 | docs/release/assets | SKIP | docs(readme): how to switch between Pocket and Full |
| `64375ad88d43` | 2026-12-12 | core | REFERENCE | fix(core): a brush chosen before the library was ever kept is kept with it, so the next session and the other interface open on it |
| `7f7ada414c49` | 2026-12-12 | pocket | SKIP | feat(android): both interfaces share the brush, mask and second colours and the light interface, so a switch keeps them |
| `9e19a7b46ae1` | 2026-12-12 | plugins-v2/store | SKIP | test(plugins): goldens follow the QR code brushes plugin 1.0.3 |
| `a40c7a7df277` | 2026-12-12 | core | REFERENCE | fix(android): plugins can ask for a file through the system's document picker |
| `bc9bf088ded7` | 2026-12-12 | docs/release/assets | SKIP | docs(readme): a picture guide to switching between Pocket and Full |
| `c89e81575733` | 2026-12-12 | docs/release/assets | SKIP | ci: the nightly's Pocket APK is built from the app's pocket flavor and signed like the tablet's |
| `cd716c7ffbed` | 2026-12-12 | android-only | LATER | fix(ui): stop floating bottom windows shaking by a pixel every frame (discord) |
| `cdb617996c76` | 2026-12-12 | plugins-v2/store | SKIP | test(plugins): goldens follow the QR code brushes plugin 1.0.4 |
| `cf0029aed8f2` | 2026-12-12 | plugins-v2/store | SKIP | test(plugins): goldens follow the QR code brushes plugin 1.0.2 |
| `de2983f81c3a` | 2026-12-12 | plugins-v2/store | SKIP | fix(plugins): QR code brushes count speed on the screen with its change capped, fade opacity evenly, space dabs as 3 to 30 px and jitter position evenly (plugin 1.0.4) |
| `df0b95d2746f` | 2026-12-12 | core | REFERENCE | feat(core): KeptColours.shared, one store of the colours per file for the whole run |
| `df72afa7de40` | 2026-12-12 | pocket | SKIP | feat(pocket): brushes, palettes and plugins opened with the app go where each belongs, and Recent artwork opens on the phone interface |
| `eb7d374bc7a7` | 2026-12-12 | core | REFERENCE | fix(studio): the drawing pad follows a dragged setting again, its redraw no longer sleeping a frame between shares on Vulkan (#562) |
| `fecebb32561a` | 2026-12-12 | gpu/engine | REFERENCE | perf(gpu): the smudge window check's finding is kept between runs for its GPU, driver and build, so OpenGL pays it once (discord) |
| `fffdf3a8fcc8` | 2026-12-12 | core | REFERENCE | feat(log): one line per refused import with source, name, size, sniffed kind, readers tried and why (discord) |
| `00cab1f7d02f` | 2026-12-13 | gpu/engine | REFERENCE | fix(gpu): a render longer than its share of the GPU no longer holds a stroke's stamps to one a frame (#566) |
| `0e0d90033b74` | 2026-12-13 | pocket | SKIP | feat(plugins): plugin folders come into Pocket's gallery, cards name what an interface lacks, and a plugin can say and ask which interface it is in |
| `156964f7734a` | 2026-12-13 | i18n | FEATURE | fix(i18n): the app starts on Android again: the message slot's closing brace is escaped, as Android's regular expressions need (#571) |
| `186cedfeec19` | 2026-12-13 | plugins-v2/store | SKIP | feat(plugins): a dab laid behind the paint already on its layer, and a plugin's brush code may read its own package's assets |
| `273cdab3710a` | 2026-12-13 | pocket | FEATURE | feat(i18n): the app, Pocket, the bundled plugins and the brush library in 29 languages, following the system's language (#487) |
| `32a1e21f4183` | 2026-12-13 | pocket | BACKPORT | fix(input): a pen's touches never reach the system's motion predictor, its odd values are made plain, and each pen's ranges are logged once (discord) |
| `46efc381fe3d` | 2026-12-13 | desktop-only | BACKPORT | fix(desktop): the first start after an update shows the window once it can draw, opens WinTab after the first frame and restarts a start stuck 30 s (discord) |
| `4810a2fdbcc9` | 2026-12-13 | pocket | FEATURE | feat(i18n): words added since the translations began go through them, the text check fits contributors' changes, a language test, and the bundled plugins packed with their translations (#487) |
| `4cc21c938d79` | 2026-12-13 | pocket | SKIP | feat(pocket): plugins in Pocket: one plugin store shared with Full, Prefs › Plugins with imports, panels and Canvas actions, and how much of a plugin each interface has |
| `503a27da7f65` | 2026-12-13 | core | BACKPORT | fix(core): background work that panics no longer stops for good: time-lapse frames, big brush pictures, plugin folders and the kept colours |
| `55fe131d3925` | 2026-12-13 | gpu/engine | REFERENCE | perf(open): a big artwork's layers read two or more at once on a tablet's budget, and its undo history read faster (#564) |
| `64e5a475dad7` | 2026-12-13 | plugins-v2/store | SKIP | feat(plugins): the QR code brushes plugin 1.0.7: blur, scatter, colour jitter, dot and spacing as the brushes' app makes them, Double brush outlines behind earlier paint, and our own drawn pictures for its built-in ones |
| `94d97e176fec` | 2026-12-13 | gpu/engine | REFERENCE | fix(studio): the drawing pad on OpenGL redraws without a frame's sleep between shares, its waits for the one context bounded, its redraw guarded and its second picture made with the pad let go (#562) |
| `a2b43344b400` | 2026-12-13 | tools/build | LATER | fix(tools): the bundled versions check reads a plugin package's manifest under either name |
| `a8bed69dddbd` | 2026-12-13 | plugins-v2/store | SKIP | test(plugins): a shared Double QR code brush draws its own pale pink body whatever the colours and lays its outline behind earlier strokes (discord) |
| `aac6f7cec122` | 2026-12-13 | pocket | SKIP | feat(pocket): 3D painting with a finger in Prefs (#561) |
| `bb934d3a2b3e` | 2026-12-13 | gpu/engine | REFERENCE | fix(brushes): a pen turns stamps from pointing right, so a right hand's hold lays them upright (discord) |
| `bfc23809c999` | 2026-12-13 | core | REFERENCE | fix(canvas): with the modify button held, a second finger or the pen reaches the canvas (#567) |
| `c25691d73cda` | 2026-12-13 | core | REFERENCE | perf(brushes): the bundled plugins' brush names are read from their cards alone and made as the app starts, off the interface's thread |
| `cd4958970746` | 2026-12-13 | pocket | SKIP | feat(pocket): plugin filters in Adjustments, plugin layer kinds and filter layers in Layers, plugin brush studios, Randomise, and Import from Files for brushes |
| `e26c9ada1b0c` | 2026-12-13 | core | REFERENCE | perf(brushes): a brush chosen makes only the big pictures its size reaches, the rest once its size does (#558) |
| `e414e243cbed` | 2026-12-13 | core | REFERENCE | test(quickshape): perfect form with every brush, tool and layer kind shows no black frame and loses no paint (#556) |
| `e42a9b9cd072` | 2026-12-13 | pocket | SKIP | feat(pocket): plugin brush rows in the brush studio, kind badges and colour labels in Layers, the Classic picker door, hidden notices and In-between in a frame's options |
| `f800b66b563e` | 2026-12-13 | core | REFERENCE | chore(release): v0.0.9-beta |
| `4bc5f923f5c9` | 2026-12-14 | pocket | FEATURE | fix(crop): the DPI field shows a point and reads a typed comma as one in every language (#573) |
| `8534acde99fc` | 2026-12-14 | gpu/engine | REFERENCE | perf(brushes): a chosen brush's pictures draw on all the cores but two (#558) |
| `9c4cc3d4c8c6` | 2026-12-14 | pocket | SKIP | feat(pocket): plugins' panels, controls, layers, textures, sounds, menus and kinds of artwork work on the phone |
| `d228d0845b9e` | 2026-12-14 | plugins-v2/store | FEATURE | fix(plugins): QR code brushes read codes by their corner marks, come in from WebP, GIF and BMP pictures, and say why a code didn't (#572) |
| `efb7dcbb914f` | 2026-12-14 | android-only | BACKPORT | fix(canvas): touches reach the canvas again after a pen hovers over it, the late-joined touch only listening (#573, #574) |
| `0043e6a93dd5` | 2026-12-15 | android-only | LATER | fix(android): the Reference window's eyedropper picks a Display P3 picture's colours by their own numbers, not sRGB's (discord) |
| `2b3b9ea46c0b` | 2026-12-15 | pocket | SKIP | test(pocket): the tablet theme's check reads its tracking as now kept to the scripts it was measured in (discord) |
| `2bf513b72156` | 2026-12-15 | plugins-v2/store | SKIP | fix(plugins): QR code brushes of the Watercolor type paint in the current colour, not black (#591) |
| `3726db93c6f2` | 2026-12-15 | gpu/engine | REFERENCE | fix(gpu): a start put on OpenGL ES by what is known of the GPU tries Vulkan again in a later build, and a lost device's log tells the last steps sent to it (#592) |
| `44d936b1aaf9` | 2026-12-15 | core | REFERENCE | fix(ipad): Liquify's sliders and the other hand-laid ones start their tracks at the row's edge (discord) |
| `4a06d1de200b` | 2026-12-15 | pocket | SKIP | feat(pocket): several Reference windows and ring panels from plugins, Copy kept for Paste, and a web panel whose renderer goes says so |
| `4ea5e9cbbf02` | 2026-12-15 | gpu/engine | BACKPORT | fix(gpu): wet paint no longer leaves blocks of old memory on Adreno's OpenGL ES, and a check at start clears new textures wherever they come out stale (discord) |
| `52d7bd43200c` | 2026-12-15 | pocket | SKIP | feat: a plugin store reading ProCraft's own list, and core plugins that can be removed and restored, on Android, Pocket and the desktop |
| `61e1064519b6` | 2026-12-15 | pocket | BACKPORT | fix: a text layer stays text through a transform, Edit Text working after; distorted or warped it is rasterized and said so (discord) |
| `67197ffc9915` | 2026-12-15 | android-only | LATER | fix(android): the Drawing Guide's toolbar fits an upright phone, Symmetry in reach (discord) |
| `6e9381902aa8` | 2026-12-15 | core | REFERENCE | fix: the Reference window shows a CMYK canvas's colours as its press prints them, as the canvas does (discord) |
| `6edb6c245321` | 2026-12-15 | core | REFERENCE | fix: the Reference window follows a stroke as it is drawn (discord) |
| `72a0ea170792` | 2026-12-15 | gpu/engine | REFERENCE | perf: Liquify draws again only where its stamps reached, not the whole canvas at each step (discord) |
| `755960016c76` | 2026-12-15 | core | REFERENCE | fix(eyedropper): a colour picked puts the paint tool in hand (discord) |
| `834db653fb8c` | 2026-12-15 | core | BACKPORT | fix(touch): a hand by the pen held over the canvas never moves the canvas or undoes (discord) |
| `8d64eaf472d4` | 2026-12-15 | pocket | FEATURE | feat: pick the app's language in the settings on Android, Pocket and the desktop, from the languages the app can show (#586) |
| `8e9010616bda` | 2026-12-15 | core | REFERENCE | fix: touch and hold picks on a screen that wobbles, a fast scrub clears, and the brush outline shows while painting until a pen has hovered (#588) |
| `964e324ea3ad` | 2026-12-15 | android-only | LATER | fix(android): Storage folder writes into a folder in Downloads without hidden files the media store drops (discord) |
| `9f8a2272af87` | 2026-12-15 | pocket | SKIP | fix(pocket): the brush studio's settings scroll to their last row on a phone, and long menus and Liquify Mode scroll on a turned one (discord) |
| `ac8ad6bcc64f` | 2026-12-15 | android-only | LATER | fix(android): labels in Arabic and other joined scripts keep their last letters, and Gallery fits its button (discord) |
| `b3fb65f619fa` | 2026-12-15 | android-only | LATER | fix(layers): the lifted row's settle test hands the let-go to the composition, and checks the settle part way (discord) |
| `b8ab53234690` | 2026-12-15 | gpu/engine | REFERENCE | fix(log): a stroke's line names the tool it lays with and says how it lays its paint: opacity, colour, the layer, a selection and the graphics API (#585) |
| `cd945bc36446` | 2026-12-15 | android-only | LATER | fix(layers): a layer held lifts as it is picked up, before it moves (discord) |
| `d25742308544` | 2026-12-15 | core | REFERENCE | fix(brushes): ibisPaint QR brushes read without their plugin say so, soften by their blur and join their engine's in every language (discord) |
| `d8052827f7bd` | 2026-12-15 | gpu/engine | REFERENCE | fix(gpu): a GPU without compute passes lays plain strokes by the plain pass, and gradual ones too where its fragment passes lay nothing (discord) |
| `dd0df1806829` | 2026-12-15 | plugins-v2/store | SKIP | fix(plugins): the folder a plugin's files pass through is no longer taken for a broken version of it (discord) |
| `f3b8211ec711` | 2026-12-15 | core | REFERENCE | fix(ios): a floating Layers panel's layer options take taps and open beside the row (discord) |
| `f7572c00dc73` | 2026-12-15 | core | REFERENCE | fix(ui): a coasting list comes to rest once too slow to see, and a tap's tremble no longer sets it coasting, so the next tap chooses (#582, #587) |
| `09086691f065` | 2026-12-16 | pocket | FEATURE | feat(actions): plugins get their own Actions tab after Help, with a puzzle-piece icon, out of Prefs, on every interface |
| `109909a19378` | 2026-12-16 | gpu/engine | REFERENCE | perf(gpu): each smudge stamp is worked out only where its tip can lay paint, about half the pixels, so a big smudge keeps up with the pen better (#596) |
| `43c7f252906a` | 2026-12-16 | gpu/engine | REFERENCE | perf: weak GPUs on Vulkan, as a Galaxy A30s's Mali-G71, show the zoomed-out canvas from its smaller copies and draw the next frame while the GPU ends one of light work, as OpenGL ES does (#595) |
| `4e4df6c7d2cd` | 2026-12-16 | gpu/engine | REFERENCE | perf: on OpenGL ES the next frame is drawn while the GPU ends one of light work, and zoomed out the canvas shows from smaller copies of its composite (#592) |
| `4f4a02535d25` | 2026-12-16 | plugins-v2/store | SKIP | test(plugins): core is the app's own file as the app knows it, so the import and update tests set it right |
| `69815e623ede` | 2026-12-16 | gpu/engine | REFERENCE | fix(smudge): a smudge blurs as its brush's blur says without dilution, so with no smudge pull it still softens in place (#598) |
| `8b1e9f41ca98` | 2026-12-16 | core | REFERENCE | fix(layers): a pinch merges two layers only from fingers half a row apart, closed 16 dp and not cancelled (#594) |
| `097073ca95f8` | 2026-12-17 | core | REFERENCE | fix(core): a frame's memory look and a read beside the frames no longer hold the canvas: up to 14 s on a busy Windows disk, 115 ms on a modelled Mali (discord) |
| `161d667b61a7` | 2026-12-17 | plugins-v2/store | SKIP | fix(plugins): QR code brushes whose pattern is one pixel draw with a square tip, and a tap lays a whole dab (discord) |
| `1f7ef60bf6b0` | 2026-12-17 | pocket | SKIP | fix(ui): a thumb's drag on the side sliders follows it with the pen held over the canvas or the touch taken back for a moment (discord) |
| `3a56f07104c2` | 2026-12-17 | gpu/engine | REFERENCE | perf(gpu): a heavy brush's stamps go to the GPU in as few pieces as it keeps up with, each rule pass over no more than its stamps, so paint trails the pen about a third less on big brushes (#554) |
| `444f2a7d8f86` | 2026-12-17 | pocket | SKIP | fix(pocket): the selection tool shows the lasso and its closing dot, the shape being dragged, the shapes joined and Automatic's threshold while a selection is made (discord) |
| `655c365cbd84` | 2026-12-17 | pocket | SKIP | fix(pocket): "+" on a brush library's page offers Create new brush, opened in the studio (Cancel takes it away), Create new set and Import from Files, where it did nothing in a library with no sets and only added a row in a set; an empty library says how to fill it (discord) |
| `75efef4bb0ba` | 2026-12-17 | desktop-only | BACKPORT | fix(desktop): a tablet driver's crash or hang in WinTab starts the app again without WinTab and no longer moves it off its graphics backend (#604) |
| `9ad7cd0b5224` | 2026-12-17 | tools/build | LATER | fix(icons): the Actions panel's Plugins tab shows its own puzzle piece, drawn hollow and thin like the other tabs' icons |
| `c28ee7498e94` | 2026-12-17 | i18n | FEATURE | fix(desktop): translated text fits its room, smaller down to four fifths and then cut short with a tip, and other scripts sit on the baseline, in every shipped language (#600) |
| `e28c40c72421` | 2026-12-17 | plugins-v2/store | SKIP | fix(plugins): the bundled QR code brushes plugin packed again with its readme's new place for Plugins |
| `fcfdbf3605e0` | 2026-12-17 | pocket | SKIP | feat(pocket): Help's Share log hands on the app's log, as the full interface's Help does (discord) |
| `fff0fb668db8` | 2026-12-17 | gpu/engine | REFERENCE | fix(save): the autosave, the brush library and the brush studio never hold the canvas or the app's thread while strokes are still being laid (discord) |
| `0bcb849d5f6b` | 2026-12-18 | gpu/engine | REFERENCE | perf(gpu): a big brush's stamps are laid in place with no copies and a shape's worked out once a tile, and the log says where the GPU's time goes, pass by pass (#554) |
| `189438a1a6b1` | 2026-12-18 | pocket | SKIP | fix(ui): menus, popovers and pages too tall for a phone scroll to their last row, on its side and above the navigation buttons (#609) |
| `369dde676eca` | 2026-12-18 | gpu/engine | REFERENCE | fix: leaving the app after a wet stroke no longer holds the canvas for seconds on a weak GPU, and wet paint without compute passes draws fewer pixels (discord) |
| `3ae73de135c5` | 2026-12-18 | gpu/engine | REFERENCE | perf(gpu): a dual brush's second that cuts its stroke is laid only where the stroke has been, each tile caught up as the stroke comes to it, and stamps laid by their rule go through all their lots in one pass (#554) |
| `512763c21f1a` | 2026-12-18 | gpu/engine | REFERENCE | fix(gpu): the passes laying a shape's stamps by their stroke's rule are made on Direct3D 12 with Windows' own shader compiler too, and a GPU whose compiler refuses them goes without them alone (#554) |
| `5e6a1d65d6dc` | 2026-12-18 | core | REFERENCE | feat(log): a stroke's line says its events' way to the app, its frames' to the screen and the whole way from the pen, and the last presses and lifts go in the log with lag and freezes, the same in every build |
| `66e0ddc9875b` | 2026-12-18 | gpu/engine | REFERENCE | fix(quickshape): a heavy brush's snapped shape follows the finger from the first move, its drag canvas made once ahead and kept, and display pipelines are made once a run rather than for every artwork (discord) |
| `8af1e1e4e9eb` | 2026-12-18 | android-only | LATER | fix(ui): a palette renames by a tap on its name with the colour panel floating too, and Compact and Cards show in the interface's language (#610) |
| `d9e90c13c260` | 2026-12-18 | pocket | SKIP | fix: a finger landing on a held QuickShape makes it perfect on Pocket too, the bar coming up on lift, and a selection drag the system takes back leaves no outline (#601) |
| `edbb31aa6cd8` | 2026-12-18 | pocket | SKIP | fix(pocket): the plugins Pocket comes with are no longer refused as needing a newer ProCraft: its library takes ProCraft's version, and a build given a version they can't run on stops (#593) |
| `f989350a0408` | 2026-12-18 | plugins-v2/store | SKIP | fix(plugins): QR code brushes plugin 1.0.12: strokes at the least spacing about 8 times lighter, no crash for a stroke begun off the canvas, and a plugin switched off says which and how to turn it on again (discord) |
| `0bfa4a36a1e4` | 2026-12-19 | core | REFERENCE | fix(brushes): stamps sized on the screen are drawn from pictures as big as they show, crisp as ones that big on the canvas (#614) |
| `16d3aeeb261c` | 2026-12-19 | pocket | FEATURE | feat(plugins): a plugin can lay pictures on the canvas and round it, arranged by hand, kept with the artwork and never part of it, have several files, photos or the clipboard's pictures picked, save a file of its own, and show rows of small buttons (discord) |
| `19ba5d6680ee` | 2026-12-19 | gpu/engine | REFERENCE | fix(log): the GPU's timings for a stroke's line are let go with a lost device, where reading one back was an error on it, and what their buffers hold is bounded and counted (#554) |
| `2c7fcd11816b` | 2026-12-19 | docs/release/assets | SKIP | feat(linux): a package for NixOS, a flake over the release's own archive: `nix run github:bearcraft-studios/procraft`, or `procraft` added to a configuration |
| `3c98ba5263a2` | 2026-12-19 | gpu/engine | REFERENCE | fix(gpu): a glaze laid in parts (a long slanting line held or drawn fast, a symmetry guide's copies) is no longer laid twice where its parts meet, up to 15 rows darker, where strokes are laid in place: the rule's passes are given whole tiles of the canvas (#554) |
| `3e4ddaf2d5ba` | 2026-12-19 | gpu/engine | REFERENCE | fix(gpu): a heavy stroke no longer vanishes as the pen lifts until all of it is laid, on a GPU that can't keep up with it (plain heavy brushes, glazes, dual brushes and erasers, 0.65 s on a tablet), and one undone meanwhile goes at once (#554) |
| `3f31677578c4` | 2026-12-19 | core | BACKPORT | perf(build): tests and lints no longer compile the whole core again each time: a debug build isn't named by its commit, whose record git writes at every look |
| `423064964d06` | 2026-12-19 | core | REFERENCE | fix(memory): a run the system ended cuts what the layers may take only where the layers held much of the app's memory, and devices cut down before are soon back at all of it (#617) |
| `54e358c947bb` | 2026-12-19 | core | BACKPORT | perf(build): an app's build no longer compiles the whole core again after a look at git: where HEAD was is watched, not the index its own look writes |
| `67b522020634` | 2026-12-19 | plugins-v2/store | FEATURE | feat(krita): Krita brushes is now Krita tools, with reference pictures on the canvas and round it as Krita has them, behind a switch on its card, and Krita's sets of them (.krf) loaded and saved (discord) |
| `67d6e4d97e7b` | 2026-12-19 | gpu/engine | REFERENCE | fix(log): a stroke's line counts a sample as painted once its paint is laid, and says how much of the stroke was still to be laid as the pen lifted and how long that took, so the log shows the lag people see on a GPU that can't keep up: it said 92 ms where the paint came 700 ms behind (#554) |
| `6ffefb2462b9` | 2026-12-19 | gpu/engine | REFERENCE | perf(gpu): the check that a dual brush's parts are carried right is made ahead on a thread of its own, so the first dual stroke on OpenGL no longer waits a second or more for it, and both checks of how strokes are laid read two small pictures of their own instead of making the brushes' (#554) |
| `83572f9ba11a` | 2026-12-19 | gpu/engine | REFERENCE | fix(gpu): a smoothed brush's stroke no longer trails the pen on a slow GPU: its end, laid anew every frame, is left out once another takes its place, and laid with fewer stamps while the GPU is behind; 13 to 48 frames a second on a modelled phone's, the finished stroke the same (discord) |
| `a0e51d51ab4e` | 2026-12-19 | core | BACKPORT | fix(desktop): Chinese, Japanese, Korean, Arabic and other scripts show on every Linux whose fonts are not in /usr/share/fonts, NixOS first: the folders the system names itself are looked in too, and fonts with every weight in one file are known |
| `b06e51f854d0` | 2026-12-19 | core | REFERENCE | feat(release): Android builds for Intel and AMD chips too (android-x86_64.apk, ProCraft and Pocket), for Chromebooks |
| `bd78343d9bac` | 2026-12-19 | gpu/engine | REFERENCE | fix(gestures): a pen or finger set to erase or smudge says so at its first stroke with the brush chosen, with the way to its page, and the top bar lights the tool in use (#617) |
| `c5269f3b02b4` | 2026-12-19 | gpu/engine | REFERENCE | perf(gpu): a stamp no longer reads the layer under it for every pixel where it isn't laid behind it (discord) |
| `c7e9f132f8c0` | 2026-12-19 | desktop-only | LATER | fix(desktop): the brush cursor's outline no longer shoots thin light lines over the canvas while drawing: its sharp corners are eased before the interface joins them (#603) |
| `d7ef7732faf1` | 2026-12-19 | pocket | SKIP | fix(pocket): on a tablet on its side a panel ends above the taskbar, so the last row of Prefs, Interface, can be reached to go back to the full interface |
| `e933e8e2612e` | 2026-12-19 | plugins-v2/store | SKIP | fix(plugins): the settings a plugin gives as it runs show on its card, and can be set there, where its file gives the card too (discord) |
| `e9f3d7ff1594` | 2026-12-19 | gpu/engine | REFERENCE | test(gpu): a dual brush's small second is judged by its work, the same counted, not by a fifth of a millisecond |
| `251606892edf` | 2026-12-20 | docs/release/assets | SKIP | docs(plugins): folders of the list's repository, their releases in stats.json, and pictures |
| `334099e87257` | 2026-12-20 | plugins-v2/store | SKIP | feat(core): the plugin store reads plugins kept in folders of the list's repository and shows a README's pictures, on the desktop too |
| `3b397a0604c5` | 2026-12-20 | pocket | SKIP | feat(plugins): the store's search clears with a tap, and a plugin's page copies its link, opens its author's page, its releases and where to support them |
| `3d37cb96c9df` | 2026-12-20 | gpu/engine | REFERENCE | fix(gpu): pencils and wet brushes paint on a PowerVR phone whose fragment passes lay nothing in place: checked ahead, laid dry by the plain pass there (discord) |
| `400185e532eb` | 2026-12-20 | plugins-v2/store | SKIP | fix(plugins): a brush file brought in while the plugin whose engine reads it is still starting (opened with the app, or just turned on) waits for it and goes to its engine, not only through the app's own reading |
| `4cab384a257f` | 2026-12-20 | gpu/engine | BACKPORT | fix(storage): an artwork's saved undo history takes a small part of the room it did, and a save writes only what is new of it instead of all of it again: an eighth on a painted canvas, a ninth on a sketch, 48 MB at most, none where the device is nearly full, and what earlier versions kept still opens (discord) |
| `752c2d265abb` | 2026-12-20 | core | REFERENCE | test(core): a pinch out from close up or held up on its way fits nothing, and a pointer stopped mid-fade gets its whole cursor (discord, #623) |
| `77411dc44592` | 2026-12-20 | gpu/engine | REFERENCE | fix(gpu): reference pictures' shader without an early return |
| `798d2155e87c` | 2026-12-20 | gpu/engine | REFERENCE | test(core): the lag table counts a round tip's quad as wide as it is drawn, and times strokes as octagons about their stamps' paint would draw them |
| `b6af1696cac1` | 2026-12-20 | pocket | SKIP | feat(android): a plugin's page in the store shows its README's pictures, large once tapped, and its card in Browse the first one, on Pocket too |
| `c6e91f4820ae` | 2026-12-20 | android-only | BACKPORT | fix(android): the hovering brush cursor stays shown for pens that only tell near or far, as a finger's gesture ends, and for the tiniest brushes (#623) |
| `d8a1b3a18f52` | 2026-12-20 | core | REFERENCE | fix(quickshape): a moving shape's smaller canvas is made coarser where memory is short (#556) |
| `f5873ca0a714` | 2026-12-20 | android-only | LATER | fix(gallery): Preview draws an artwork again only when it shows at another size (#617) |
| `f8e286c3ae6f` | 2026-12-20 | core | BACKPORT | fix(memory): an artwork opened for a preview, an export or a package has its canvas made one at a time and lets it go when another opens, and an artwork left as it opens is made no further (#617) |
| `fafad29143a1` | 2026-12-20 | plugins-v2/store | FEATURE | fix(plugins): a QR code brush whose pictures its code doesn't hold says which brush and what stands in (#622) |
| `fe0a3af9d1a8` | 2026-12-20 | gpu/engine | BACKPORT | fix(memory): a group of more layers than fit on the GPU is composited a few layers at a time, not all of them at once (#617) |
| `0158d6467a91` | 2026-12-21 | desktop-only | BACKPORT | fix(desktop): popovers and sliders with no room for them no longer end the app |
| `0b37040c4872` | 2026-12-21 | plugins-v2/store | SKIP | fix(desktop): a plugin store download cut short is asked for again, not kept |
| `2c47a2b69073` | 2026-12-21 | core | REFERENCE | fix(core): what is known of the steps read back is held boxed, the session's state small enough to move |
| `4b5e820a07df` | 2026-12-21 | desktop-only | BACKPORT | fix(desktop): answering No to deleting an artwork for good keeps it |
| `787a5e269d94` | 2026-12-21 | core | REFERENCE | test(quickshape): the Reference window's reads beside a heavy shape are bound to come during it and each give a picture, not to a count its waits for the frames can't keep |
| `7c1ed1eb04dd` | 2026-12-21 | pocket | SKIP | fix(pocket): a text layer transformed before any text was edited keeps its words |
| `8c9220dfe008` | 2026-12-21 | core | REFERENCE | fix(core): the session's state is small enough to move again: the pictures laid round the canvas are held boxed |
| `9b1c2e15384f` | 2026-12-21 | gpu/engine | REFERENCE | fix(board): a reference picture's crop handle dragged to the far edge no longer ends the app |
| `e6782548f8d3` | 2026-12-21 | core | BRING | fix(liquify): Push with a small size and any distortion no longer ends the app |
| `efb079d43fd3` | 2026-12-21 | gpu/engine | REFERENCE | fix(gpu): the pass count's thread-local passes clippy built for Android |
| `f205d78d626b` | 2026-12-21 | gpu/engine | BACKPORT | fix(history): an undo step that can't give back a plugin layer's items or paint kept off the canvas is neither kept nor opened, and one read back empties no layer's data |
