# Upstream review: 2026-12-24

Status: reviewed upstream `bearcraft-studios/procraft` main at `639301c35efa` (2026-12-24).
This review follows the policy in [HANACREATE_ENGINE_REWRITE_PLAN.md](HANACREATE_ENGINE_REWRITE_PLAN.md).
Upstream is a reference source. HanaCreate does not merge upstream main.

## Range and method

- Previous reviewed upstream commit: `5ba35393c885` (2026-12-23).
- Merge base: `237022d2a42e` (2026-11-23).
- Upstream range: 98 commits from 2026-12-23 to 2026-12-24. The net diff touches 412 files with +38,244 and -8,504 lines.
- Local main has 94 commits since the merge base, including the 3 cherry-picks recorded in the 2026-12-23 review.
- 65 of the 98 upstream commits touch at least one file that local main also changed. Direct cherry-picks conflict widely.
- Candidate fixes were tested with `git cherry-pick --no-commit` in a temporary worktree against main. 53 fixes were tested. Two applied cleanly: `4bf7b6b5` and `44921592`. Neither was applied to main.
- `639301c35efa` was pinned as an extra newer commit in the 2026-12-23 review note. It is inside this range and has a disposition here.

## Disposition summary

| Disposition | Commits | Meaning |
| --- | ---: | --- |
| BRING | 2 | Applies cleanly to main right now. Self-contained, high-value fix for the current Android tablet app, iPad app or desktop app. |
| BACKPORT | 51 | High-value fix that needs a manual backport because local files moved or the fix depends on upstream-only code. |
| REFERENCE | 8 | Design evidence, tests or regression scenarios for the native HanaCreate crates, or selected work kept for a later port. Do not port the legacy code wholesale. |
| FEATURE | 11 | Product feature to schedule deliberately. Too large or too broad for a migration cherry-pick. |
| LATER | 17 | Valid upstream fix or test improvement that is not on this shortlist. Revisit if the priority changes. |
| SKIP | 9 | Out of scope for HanaCreate product identity or platform direction. |

## What to bring now: 2 clean cherry-picks

Both applied cleanly with `git cherry-pick --no-commit` against local `main`, and both are applied on main: `4bf7b6b5` as `56e533e6` and `44921592` as `125f82de`.

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `4bf7b6b5da38` | 2026-12-24 | 1 | fix(desktop): saving, exporting and sharing into a folder write over no file the dialog didn't ask about | Prevents loss of an existing file. Includes tests. |
| `44921592765f` | 2026-12-24 | 2 | fix(engine): a big artwork shared as a package opens again, and a PSD over its format's 4 GB is told, not written broken | Prevents a broken save and handles large ZIP packages. Includes tests. |

## Backport shortlist

These fixes matter to the current product but conflict with local main or depend on upstream files that HanaCreate does not have.
Adapt them by hand onto the local legacy path, with their tests.
Do not pull in the surrounding upstream refactors.

### Save, brush and settings data safety

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `91e35e7c32d7` | 2026-12-23 | 6 | fix(save): with a tool open, the autosave keeps the artwork as it was before the tool | Save integrity fix. Conflicts with local save flow. |
| `37af7840604a` | 2026-12-23 | 1 | fix(save): an autosave with a tool open waits for the layers a transform turned to be laid again | Small core follow-up to the autosave fix. |
| `27d4462880ca` | 2026-12-23 | 8 | fix(core): a save waits for no turned layer to be laid, and says it is still to be | Broad core save and transform fix. |
| `8f189a7dde82` | 2026-12-24 | 6 | fix(core): another layer chosen after a transform doesn't lay the turned one at once | Follow-up in the transform save cluster. |
| `194865ab92bb` | 2026-12-24 | 3 | fix(core): no turned layer is laid while the pen waits for a save | Follow-up in the transform save cluster. |
| `d6426dee39f1` | 2026-12-24 | 5 | fix(core): a slow disk no longer puts off the next save of an artwork being drawn | Save responsiveness fix. |
| `c21095a7514f` | 2026-12-24 | 5 | fix(core): saves and frames hold the canvas for moments at a time, on a slow disk too | Core and GPU save hold fix. |
| `dd57d7267b57` | 2026-12-24 | 7 | fix(core): no frame and no save's share waits for the GPU with the canvas held | Core and GPU wait fix. |
| `e791fbea1296` | 2026-12-24 | 3 | fix(core): the brush library, its index and the palettes are flushed to the disk before they replace the last ones | Direct continuation of the save-safety work. Uses `storage::flush`. |
| `054e0276d5cf` | 2026-12-24 | 12 | fix(core): undoing crops and flips, copying layers and moving text keep every layer as it was, and every change is saved | Broad undo and layer data safety fix. |
| `1fc8d209fc23` | 2026-12-24 | 44 | fix: settings, brush libraries and palettes that can't be read are told of and set aside on every platform | Broad settings recovery fix. |
| `9c3d3de3d7cf` | 2026-12-24 | 40 | fix(brushes): renaming, moving, resetting or deleting a brush, set or library reaches the one picked, or none if it is gone, whatever joined or left the library meanwhile | Broad brush identity fix. |
| `d8d3a59180e3` | 2026-12-24 | 5 | fix(brushes): an artwork opened while the last one's brushes are still being kept waits for them, so brushes just brought in aren't lost | Brush save race. |
| `b12b86c6aedb` | 2026-12-24 | 6 | fix(android): running out of memory fails one import alone, and the artwork is saved as the app closes | Android OOM and close save safety fix. |
| `d8af23b1ad36` | 2026-12-24 | 3 | fix: a long video, a broken brush file or several files picked at once no longer end the app or are passed over | Cross-platform import robustness fix. |
| `ac0a4c30dff8` | 2026-12-24 | 7 | fix: a studio, an editor or a question left open no longer acts on the next artwork, and a save that fails under one is told | Stale interface and failed save fix. |
| `435ec24e0fdc` | 2026-12-24 | 2 | fix(folders): an artwork opened while its newer package is read from a plugin's folder is not replaced | Core package race fix. |
| `b39c01665efa` | 2026-12-24 | 4 | fix(plugins): an artwork opened while a plugin's import is read isn't replaced, and it counts as open from the moment it is opened | Core plugin import race fix. |
| `2cf169cbea6b` | 2026-12-24 | 8 | fix(desktop): palettes, gradients, canvas sizes, gestures and settings changed in two open windows are all kept, not only the last one's | Desktop multi-window settings fix. |
| `85ba1e3a0ba2` | 2026-12-24 | 2 | fix(core): the parts a session shares stay small enough to make on a small stack | Prevents small-stack failures. |
| `583254eff33e` | 2026-12-23 | 1 | perf(core): what a session last showed is held boxed, so the session is small enough to move | Session stack safety fix. |
| `26816ca942cd` | 2026-12-24 | 5 | fix(core): opening an artwork takes the canvas once, not twice in one line; a test that waits for itself says so | Core open lock fix. |
| `6919fbea17d2` | 2026-12-24 | 8 | fix(core): a plugin reading or painting no longer cuts a stroke, transform or adjustment short, nor paints on another artwork | Plugin concurrency fix. Depends on upstream plugin host changes. |

### Desktop, Android and iPad fixes

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `cb0cde188df8` | 2026-12-23 | 18 | fix(import): a camera's photo brought in stands upright, not on its side | Cross-platform camera import fix. |
| `e1a107b1744b` | 2026-12-23 | 3 | fix(desktop): a picture or video still being brought in as its artwork is left is kept with it, not lost nor put on the next | Desktop import race fix. |
| `14795b44e28e` | 2026-12-23 | 31 | fix(desktop): a second ProCraft leaves the first one's brush library and open artwork alone | Desktop multi-instance safety fix. |
| `11c30e516a4c` | 2026-12-23 | 9 | fix(desktop): a held key repeats only undo, the view, the brush's size and a transform's arrows, typed names are kept as their panel closes, shared files replace none, an artwork dragged out is written off the window's thread, and SIGTERM saves | Broad desktop input and save fix. |
| `1730d7fbf47f` | 2026-12-23 | 1 | fix(desktop): OK to an artwork being open in another window no longer erases one the trash refused, only the question naming it does | Desktop trash safety fix. |
| `b825f1a08ad4` | 2026-12-23 | 3 | fix(desktop): dropping onto an artwork open in another window, or stacking with it, leaves it where that window saves it | Desktop multi-instance fix. |
| `c90c8eafec50` | 2026-12-23 | 1 | fix(desktop): a third ProCraft started leaves the brushes of a second one still open alone | Desktop multi-instance fix. |
| `90749d84fbbc` | 2026-12-23 | 6 | fix(desktop): the time-lapse replay dragged shows the frames as it goes, not only once let go (#638) | Desktop playback fix. |
| `2e57ae842e85` | 2026-12-24 | 11 | fix(ipad): deleting, copying or opening a brush, set or library takes the one picked, whatever joined or left meanwhile | iPad brush selection fix. |
| `e5a7251385bd` | 2026-12-24 | 2 | fix(android): saving to the device never takes away a file it couldn't write over | Android save safety fix. |
| `fd2cfe84b9c9` | 2026-12-24 | 2 | fix(android): Save to Gallery still works once 32 pictures there have the same name | Android gallery naming fix. |
| `29cbf4c1b7b8` | 2026-12-24 | 29 | fix(desktop): brushes that can't be read or kept are told of, not passed over | Desktop brush error reporting fix. |
| `b049d481bb6a` | 2026-12-24 | 15 | fix: a menu or delete question open while brushes or palettes come in keeps to the one it was asked of | Cross-platform dialog state fix. |
| `66ed20615c7d` | 2026-12-24 | 6 | fix(desktop): what Delete asks about is taken as it is answered, and the joined tests lint clean | Desktop delete race fix. |
| `6fdb8b859a6b` | 2026-12-24 | 2 | fix(desktop): every video shows in the colours it says it has on Windows, also where they are known only once its first frame is decoded | Windows video colour fix. |
| `d11b74cd22a1` | 2026-12-24 | 12 | fix: brushes and files brought in from other apps all come in, and once, also as an artwork is opened or left | Cross-platform import race fix. |

### GPU, canvas, brush and performance fixes

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `ead6f7325f39` | 2026-12-23 | 8 | fix(gpu): wet paint and dual brushes keep their grain on an Adreno whose compute passes can't be used | Adreno GPU compatibility fix. |
| `e8edaea70393` | 2026-12-23 | 18 | fix(core): a vector layer's transform shows at once and its strokes are laid again beside the canvas a share a frame, no frame waiting for the GPU or making a canvas with the artwork held | Core and GPU frame fix. |
| `497b1e1961d4` | 2026-12-24 | 6 | perf(gpu): the canvas zoomed out is kept as the screen shows it while the view rests, read once a pixel, the average taken only where it changed (#632, #644) | GPU performance fix. |
| `f144bee4f5db` | 2026-12-24 | 7 | fix(gpu): a stroke drawn behind one still being laid is laid as a drawn stroke, not a short share a frame (#632) | GPU stroke ordering fix. |
| `0a7ee88d828c` | 2026-12-24 | 7 | perf(gpu): the textures a canvas or a stroke needs are cleared in one submission a frame, not one each | GPU submission performance fix. |
| `a658394c9f13` | 2026-12-24 | 32 | fix(brushes): brushes read from other apps' files thin and fade with the pen's speed as they do there | Brush speed parity fix. |
| `3c4911ac39e5` | 2026-12-24 | 2 | fix(import): brushes read from other apps' files follow the pressure as those files say, down to a hairline (#471) | Brush pressure parity fix. |
| `4b9e3dd139f1` | 2026-12-24 | 12 | perf: the lasso fill brush keeps up with the pen on weak tablets, and taps are answered while it draws (#644) | Core, GPU and engine performance fix. |
| `a572c8551465` | 2026-12-24 | 1 | fix(gpu): a big canvas low on graphics memory keeps every layer's pixels, and quick changes undo in order | GPU memory safety fix. |
| `c07596545a4d` | 2026-12-24 | 3 | fix(engine): a brush keeps its own speed range and speed amounts past 1 when they are set, not cut to 1 | Engine brush settings fix. |
| `c7a650b3e5c4` | 2026-12-24 | 1 | fix(core): the app's calls really go before the next frame on a slow tablet, not one frame each (#644) | Core frame scheduling fix. |
| `f8f65cf9d007` | 2026-12-24 | 5 | fix(gpu): a fill or held line drawn under a blurring filter layer, or among many layers, no longer loses frames (#644) | GPU frame loss fix. |

## Reference for the native engine rewrite

These commits are not candidates for the legacy path.
Keep them as design evidence, test cases and regression scenarios for `hanacreate-document`, `hanacreate-engine`, `hanacreate-renderer` and `hanacreate-storage`.

- **Diagnostics and logging.** `4e149e57`, `6e5b4785`. Record the backend reason and build information, stroke frame timing and who held the canvas during a freeze. Useful fields for native renderer diagnostics.
- **GPU and core performance baselines.** `c029ef87`, `2205d7d4`, `185252df`. Measure fill latency behind the pen, light-pen frame cost behind a heavy brush, and the two base64 reading paths. Keep these as regression scenarios for the native engine.
- **Save and time-lapse disk behavior.** `8255a668`, `24e7e791`. Cover autosave timing on a busy disk and a late time-lapse frame that must not count as lost.
- **Brush speed parity.** `fcab42ff`. Use the quick flick case as a brush speed regression scenario for the native engine and renderer.

## Product features to schedule

| Area | Commits | Scope |
| --- | --- | --- |
| Plugin version 2 capabilities | `0475f788`, `b6e1e240`, `2bc339b0` | Plugins read recent colours and brushes, pick a brush by key, and receive picked files, brush rows, pictures, marks, key panels and shortcuts. Tweening, Pop-up palette, layer tools and keyboard shortcuts move to version 2. Broad core and plugin work. |
| Brush zip import | `a8325504` | Import each brush file in a zip as brush packs from the web do. |
| Plugin browser and bundled list | `64ff4e99`, `c55c879d`, `af915aa6`, `93703949` | Built-in plugins share one list with the rest, Browse filters by installed state, plugin pages show facts, author and README, and Browse opens in a window over the app. Large core and platform UI change. |
| Plugin cards and controls | `cc253543`, `4deccc5b`, `49db4427` | Colour wheel for plugin colours, resizable plugin interface window, foldable plugin cards with trash, switch and settings. Large UI change across platforms. |

## Skip

- **Plugin store, host and packaging work.** `9ac5b707`, `78605b3d`, `8e125e5c`, `e9d9fe23`, `f8f72e13`, `5d52e29a`, `614aca05`. These cover the upstream plugin update rule, plugin v2 documentation, bundled plugin metadata, shared `crates/craft-plugin-host` changes and plugin packing. They follow upstream product identity and plugin host work skipped by earlier reviews.
- **ProCraft Pocket.** `d970f2b2`, `1cee0633`. HanaCreate has no phone interface and targets tablets first.

## Not selected now

- `639301c35efa` is an iPad compile follow-up for the newer held-slider and plugin-card UI work. It was already pinned as an extra newer commit in the 2026-12-23 review note.
- `c3fd7bf3`, `79ecd44e`, `4fd9e545`, `49390cc9`, `8a8fb79d` are plugin v2 fixes or follow-ups that depend on the upstream plugin host and browser.
- `176ad28c`, `d6c140cd`, `f4de6840` are QR code plugin brush fixes that touch upstream `plugins/ibis-brushes` files. The QR brush feature is not ported.
- `c9279666` is a one-file Windows video colour fix for imported or replayed video. It is valid but lower priority than the listed desktop fixes.
- `4bada794`, `fee13fb1`, `d1fab0a0`, `c022809b`, `da09ad48`, `e464c965`, `6488a0be` are small test or test-support changes. They apply only around upstream-specific tests.

## How this review is recorded

- `tools/refresh-procraft-reference.sh` pins the 72 selected commits from this review under `refs/hanacreate/procraft/commit/<12>`. The earlier extra pin `639301c35efa` remains in the script. Run it to refresh refs. It never merges or checks out anything.
- The latest upstream tag remains `v0.0.9-beta-nightly.20261219.1` (2026-12-19, `b06e51f8`), pinned at `refs/hanacreate/procraft/tag/<tag>`. The latest stable upstream tag remains `v0.0.9-beta` (release commit `f800b66b`, 2026-12-13). These are upstream releases, not HanaCreate releases.
- [HANACREATE_ENGINE_REWRITE_PLAN.md](HANACREATE_ENGINE_REWRITE_PLAN.md) links to this review.
- This document lists every upstream commit in the appendix so a later reader can audit any decision.

## Appendix: all 98 upstream commits

Disposition legend: BRING, BACKPORT, REFERENCE, FEATURE, LATER, SKIP.

| Commit | Date | Area | Disposition | Subject |
| --- | --- | --- | --- | --- |
| `9ac5b7077e00` | 2026-12-23 | plugins/store | SKIP | fix(plugins): a plugin whose newest release needs a newer app is no longer offered as an update |
| `0475f7884a43` | 2026-12-23 | plugins/API | FEATURE | feat(plugins): a plugin reads the recent colours and brushes and chooses a brush by its key |
| `b6e1e2405708` | 2026-12-23 | plugins/bundled | FEATURE | feat(plugins): Tweening and Pop-up palette are version 2 plugins, with what people set for them kept |
| `78605b3d2185` | 2026-12-23 | plugins/docs | SKIP | docs(plugins): how each plugin that comes with the app moves to version 2, and how to move one |
| `8e125e5c095b` | 2026-12-23 | plugins/bundled | SKIP | chore(plugins): the plugins the app comes with are by bearinmindcat with plainer descriptions, a version each |
| `c3fd7bf36e76` | 2026-12-23 | plugins/kit | LATER | fix(plugins): a version 2 plugin built with the plugin kit counts as changed when the kit does |
| `79ecd44e2e19` | 2026-12-23 | plugins/update | LATER | fix(plugins): the app updated while it was open no longer asks to start with plugins off, as if it had crashed |
| `a8325504c26c` | 2026-12-23 | brushes/import | FEATURE | feat(brushes): a zip of brush files brings each of them in, as packs from the web come |
| `cb0cde188df8` | 2026-12-23 | import/camera | BACKPORT | fix(import): a camera's photo brought in stands upright, not on its side |
| `e1a107b1744b` | 2026-12-23 | desktop/import | BACKPORT | fix(desktop): a picture or video still being brought in as its artwork is left is kept with it, not lost nor put on the next |
| `14795b44e28e` | 2026-12-23 | desktop/instances | BACKPORT | fix(desktop): a second ProCraft leaves the first one's brush library and open artwork alone |
| `11c30e516a4c` | 2026-12-23 | desktop/input | BACKPORT | fix(desktop): a held key repeats only undo, the view, the brush's size and a transform's arrows, typed names are kept as their panel closes, shared files replace none, an artwork dragged out is written off the window's thread, and SIGTERM saves |
| `d970f2b2a2a4` | 2026-12-23 | pocket | SKIP | fix(pocket): an artwork that can't be opened says so, and freezes and the device's states go in the log as on the tablet |
| `91e35e7c32d7` | 2026-12-23 | save/autosave | BACKPORT | fix(save): with a tool open, the autosave keeps the artwork as it was before the tool |
| `1730d7fbf47f` | 2026-12-23 | desktop/trash | BACKPORT | fix(desktop): OK to an artwork being open in another window no longer erases one the trash refused, only the question naming it does |
| `b825f1a08ad4` | 2026-12-23 | desktop/instances | BACKPORT | fix(desktop): dropping onto an artwork open in another window, or stacking with it, leaves it where that window saves it |
| `c90c8eafec50` | 2026-12-23 | desktop/instances | BACKPORT | fix(desktop): a third ProCraft started leaves the brushes of a second one still open alone |
| `ead6f7325f39` | 2026-12-23 | gpu/adreno | BACKPORT | fix(gpu): wet paint and dual brushes keep their grain on an Adreno whose compute passes can't be used |
| `e8edaea70393` | 2026-12-23 | core/frame | BACKPORT | fix(core): a vector layer's transform shows at once and its strokes are laid again beside the canvas a share a frame, no frame waiting for the GPU or making a canvas with the artwork held |
| `90749d84fbbc` | 2026-12-23 | desktop/replay | BACKPORT | fix(desktop): the time-lapse replay dragged shows the frames as it goes, not only once let go (#638) |
| `37af7840604a` | 2026-12-23 | save/autosave | BACKPORT | fix(save): an autosave with a tool open waits for the layers a transform turned to be laid again |
| `64ff4e99128d` | 2026-12-23 | plugins/browse | FEATURE | feat(plugins): the plugins that come with the app are in one list with the rest, and a removed one installs again from Browse, offline too |
| `c55c879db0d3` | 2026-12-23 | plugins/browse | FEATURE | feat(plugins): Browse shows all plugins, only those installed or only those not |
| `af915aa65d40` | 2026-12-23 | plugins/browse | FEATURE | feat(plugins): a plugin's page has its facts, Install or Remove and Copy link, its author's page and its README with styles and links |
| `937039490454` | 2026-12-23 | plugins/browse | FEATURE | feat(plugins): Browse plugins opens in a window over the whole app, its cards in columns and a plugin's page beside the list |
| `e9d9fe23e7d8` | 2026-12-23 | plugins/host | SKIP | chore(plugins): the shared plugin code synced, Restricted mode's words in it |
| `583254eff33e` | 2026-12-23 | core/session | BACKPORT | perf(core): what a session last showed is held boxed, so the session is small enough to move |
| `4bada79415de` | 2026-12-23 | desktop/tests | LATER | test(desktop): the test of OK to an artwork open elsewhere draws the whole gallery |
| `fee13fb1eb76` | 2026-12-23 | plugins/tests | LATER | test(plugins): two comments say what the tests hold |
| `27d4462880ca` | 2026-12-23 | core/save | BACKPORT | fix(core): a save waits for no turned layer to be laid, and says it is still to be |
| `8f189a7dde82` | 2026-12-23 | core/transform | BACKPORT | fix(core): another layer chosen after a transform doesn't lay the turned one at once |
| `194865ab92bb` | 2026-12-23 | core/save | BACKPORT | fix(core): no turned layer is laid while the pen waits for a save |
| `8255a6685dbf` | 2026-12-23 | core/tests | REFERENCE | test(core): the autosave's test leaves out what a busy disk takes to write |
| `d1fab0a032d6` | 2026-12-23 | plugins/tests | LATER | test(plugins): the requests' test waits for the file question as for the rest |
| `4e149e570bed` | 2026-12-24 | diagnostics/log | REFERENCE | feat(log): the shared log says why the app isn't on Vulkan and in which build (#632) |
| `497b1e1961d4` | 2026-12-24 | gpu/perf | BACKPORT | perf(gpu): the canvas zoomed out is kept as the screen shows it while the view rests, read once a pixel, the average taken only where it changed (#632, #644) |
| `6e5b478594ff` | 2026-12-24 | diagnostics/log | REFERENCE | feat(log): a stroke's line says where its frames' time went, and a freeze's who held the canvas (#632) |
| `f144bee4f5db` | 2026-12-24 | gpu/strokes | BACKPORT | fix(gpu): a stroke drawn behind one still being laid is laid as a drawn stroke, not a short share a frame (#632) |
| `cc2535436f29` | 2026-12-24 | plugins/UI | FEATURE | feat(plugins): a plugin's colours are picked on the colour wheel, and an installed plugin's card no longer lists what it can do |
| `4deccc5b6f2c` | 2026-12-24 | plugins/UI | FEATURE | feat(plugins): the interface's size follows its slider as it is dragged, the slider in a small window of its own |
| `49db44271ada` | 2026-12-24 | plugins/UI | FEATURE | feat(plugins): a plugin's card folds, with a trash, a switch and its settings at its foot, and what a switch moves goes there smoothly |
| `0a7ee88d828c` | 2026-12-24 | gpu/perf | BACKPORT | perf(gpu): the textures a canvas or a stroke needs are cleared in one submission a frame, not one each |
| `a658394c9f13` | 2026-12-24 | brushes/speed | BACKPORT | fix(brushes): brushes read from other apps' files thin and fade with the pen's speed as they do there |
| `3c4911ac39e5` | 2026-12-24 | brushes/pressure | BACKPORT | fix(import): brushes read from other apps' files follow the pressure as those files say, down to a hairline (#471) |
| `176ad28c7d79` | 2026-12-24 | plugins/qr-brushes | LATER | fix(plugins): QR code brushes draw as thin as their thickness and the pen's pressure say, not 1.4 px thicker, a light touch a hairline (#471) |
| `d6c140cd16d6` | 2026-12-24 | plugins/qr-brushes | LATER | fix(plugins): QR code brushes thin and fade by the hand's speed on the screen at any zoom, not only with the whole canvas in view |
| `c9279666be02` | 2026-12-24 | desktop/video | LATER | fix(desktop): an imported or replayed video shows in the colours it says it has on Windows, not those its size is taken for |
| `c022809bb49d` | 2026-12-24 | desktop/tests | LATER | test(desktop): a drag that never rests shows many pictures, not the few a stopped reader passes |
| `2bc339b05182` | 2026-12-24 | plugins/v2 | FEATURE | feat(plugins): version 2 plugins get the picked files, brush rows, pictures, marks, key panels and shortcuts, and layer tools and keyboard shortcuts move to it |
| `d6426dee39f1` | 2026-12-24 | save/disk | BACKPORT | fix(core): a slow disk no longer puts off the next save of an artwork being drawn |
| `dd57d7267b57` | 2026-12-24 | core/gpu | BACKPORT | fix(core): no frame and no save's share waits for the GPU with the canvas held |
| `4b9e3dd139f1` | 2026-12-24 | gpu/perf | BACKPORT | perf: the lasso fill brush keeps up with the pen on weak tablets, and taps are answered while it draws (#644) |
| `2e57ae842e85` | 2026-12-24 | ipad/brushes | BACKPORT | fix(ipad): deleting, copying or opening a brush, set or library takes the one picked, whatever joined or left meanwhile |
| `e791fbea1296` | 2026-12-24 | save/flush | BACKPORT | fix(core): the brush library, its index and the palettes are flushed to the disk before they replace the last ones |
| `d11b74cd22a1` | 2026-12-24 | imports | BACKPORT | fix: brushes and files brought in from other apps all come in, and once, also as an artwork is opened or left |
| `ac0a4c30dff8` | 2026-12-24 | UI/state | BACKPORT | fix: a studio, an editor or a question left open no longer acts on the next artwork, and a save that fails under one is told |
| `435ec24e0fdc` | 2026-12-24 | core/folders | BACKPORT | fix(folders): an artwork opened while its newer package is read from a plugin's folder is not replaced |
| `4bf7b6b5da38` | 2026-12-24 | desktop/save | BRING | fix(desktop): saving, exporting and sharing into a folder write over no file the dialog didn't ask about |
| `29cbf4c1b7b8` | 2026-12-24 | desktop/brushes | BACKPORT | fix(desktop): brushes that can't be read or kept are told of, not passed over |
| `b049d481bb6a` | 2026-12-24 | UI/dialogs | BACKPORT | fix: a menu or delete question open while brushes or palettes come in keeps to the one it was asked of |
| `054e0276d5cf` | 2026-12-24 | core/undo | BACKPORT | fix(core): undoing crops and flips, copying layers and moving text keep every layer as it was, and every change is saved |
| `6919fbea17d2` | 2026-12-24 | plugins/concurrency | BACKPORT | fix(core): a plugin reading or painting no longer cuts a stroke, transform or adjustment short, nor paints on another artwork |
| `44921592765f` | 2026-12-24 | engine/zip | BRING | fix(engine): a big artwork shared as a package opens again, and a PSD over its format's 4 GB is told, not written broken |
| `a572c8551465` | 2026-12-24 | gpu/memory | BACKPORT | fix(gpu): a big canvas low on graphics memory keeps every layer's pixels, and quick changes undo in order |
| `9c3d3de3d7cf` | 2026-12-24 | brushes/identity | BACKPORT | fix(brushes): renaming, moving, resetting or deleting a brush, set or library reaches the one picked, or none if it is gone, whatever joined or left the library meanwhile |
| `d8d3a59180e3` | 2026-12-24 | brushes/save | BACKPORT | fix(brushes): an artwork opened while the last one's brushes are still being kept waits for them, so brushes just brought in aren't lost |
| `1fc8d209fc23` | 2026-12-24 | settings/recovery | BACKPORT | fix: settings, brush libraries and palettes that can't be read are told of and set aside on every platform |
| `b39c01665efa` | 2026-12-24 | plugins/race | BACKPORT | fix(plugins): an artwork opened while a plugin's import is read isn't replaced, and it counts as open from the moment it is opened |
| `2cf169cbea6b` | 2026-12-24 | desktop/settings | BACKPORT | fix(desktop): palettes, gradients, canvas sizes, gestures and settings changed in two open windows are all kept, not only the last one's |
| `b12b86c6aedb` | 2026-12-24 | android/oom | BACKPORT | fix(android): running out of memory fails one import alone, and the artwork is saved as the app closes |
| `d8af23b1ad36` | 2026-12-24 | import/robustness | BACKPORT | fix: a long video, a broken brush file or several files picked at once no longer end the app or are passed over |
| `c21095a7514f` | 2026-12-24 | core/disk | BACKPORT | fix(core): saves and frames hold the canvas for moments at a time, on a slow disk too |
| `da09ad4895ea` | 2026-12-24 | tests | LATER | test: the joined branches' tests keep to folders and names of their own |
| `e5a7251385bd` | 2026-12-24 | android/save | BACKPORT | fix(android): saving to the device never takes away a file it couldn't write over |
| `66ed20615c7d` | 2026-12-24 | desktop/delete | BACKPORT | fix(desktop): what Delete asks about is taken as it is answered, and the joined tests lint clean |
| `85ba1e3a0ba2` | 2026-12-24 | core/stack | BACKPORT | fix(core): the parts a session shares stay small enough to make on a small stack |
| `26816ca942cd` | 2026-12-24 | core/open | BACKPORT | fix(core): opening an artwork takes the canvas once, not twice in one line; a test that waits for itself says so |
| `f8f72e13f1bd` | 2026-12-24 | plugins/package | SKIP | chore(plugins): QR code brushes, Keyboard shortcuts and Layer tools packed again from their folders |
| `6fdb8b859a6b` | 2026-12-24 | desktop/video | BACKPORT | fix(desktop): every video shows in the colours it says it has on Windows, also where they are known only once its first frame is decoded |
| `c07596545a4d` | 2026-12-24 | engine/brushes | BACKPORT | fix(engine): a brush keeps its own speed range and speed amounts past 1 when they are set, not cut to 1 |
| `f4de68403b68` | 2026-12-24 | plugins/qr-brushes | LATER | fix(plugins): a hard QR code pen touching lightly still draws its thinnest line, not nothing |
| `fcab42ff8ca8` | 2026-12-24 | brushes/tests | REFERENCE | test(brushes): a quick flick with a brush of another app's file thins and fades as its rule says |
| `c7a650b3e5c4` | 2026-12-24 | core/frame | BACKPORT | fix(core): the app's calls really go before the next frame on a slow tablet, not one frame each (#644) |
| `f8f65cf9d007` | 2026-12-24 | gpu/frames | BACKPORT | fix(gpu): a fill or held line drawn under a blurring filter layer, or among many layers, no longer loses frames (#644) |
| `4fd9e5457e40` | 2026-12-24 | plugins/folders | LATER | fix(plugins): an artwork opened or painted on while its newer package is read from a plugin's folder stays, and what came is kept beside it at once |
| `49390cc9fea7` | 2026-12-24 | plugins/v2 | LATER | fix(plugins): a version 2 plugin's card says what of it works on this device, and a panel asking for a key takes only a keyboard's |
| `8a8fb79d9c8b` | 2026-12-24 | plugins/v2 | LATER | fix(plugins): a version 2 plugin's action under a switch that is off doesn't run, and a control it sets as it is already isn't kept again |
| `5d52e29a74c3` | 2026-12-24 | plugins/package | SKIP | chore(plugins): QR code brushes and Storage folder packed again from their folders |
| `614aca05c08b` | 2026-12-24 | plugins/build | SKIP | build(plugins): packing leaves the files of plugins that haven't changed as they are |
| `e464c9653438` | 2026-12-24 | core/tests | LATER | chore(core): which thread took the canvas last is kept for the tests alone (#644) |
| `c029ef8714fa` | 2026-12-24 | core/tests | REFERENCE | test(core): a growing fill may show 200 ms behind the pen on a busy PC, a third of what it was (#644) |
| `24e7e791bf62` | 2026-12-24 | core/tests | REFERENCE | test(core): a time-lapse frame kept late by a busy disk isn't taken for a lost one |
| `6488a0bead84` | 2026-12-24 | android/tests | LATER | test(android): the studio's end forgets its new brush by the brush's lasting id |
| `185252df8fa4` | 2026-12-24 | engine/tests | REFERENCE | test(engine): the two ways of reading base64 are timed in turns |
| `1cee0633469c` | 2026-12-24 | pocket/tests | SKIP | test(pocket): making a library from the libraries' plus isn't taken for a brush made straight from it |
| `fd2cfe84b9c9` | 2026-12-24 | android/gallery | BACKPORT | fix(android): Save to Gallery still works once 32 pictures there have the same name |
| `2205d7d4e1f8` | 2026-12-24 | core/tests | REFERENCE | test(core): the light pen behind a heavy brush is held to the renders it takes today, its text saying what is still slow |
| `639301c35efa` | 2026-12-24 | ipad/compile | LATER | fix(ipad): the held slider's window and a plugin card's fold compile |
