# Upstream review: 2026-12-23

Status: reviewed upstream `bearcraft-studios/procraft` main at `5ba35393` (2026-12-23).
This review follows the policy in [HANACREATE_ENGINE_REWRITE_PLAN.md](HANACREATE_ENGINE_REWRITE_PLAN.md).
Upstream is a reference source. HanaCreate does not merge upstream main.

## Range and method

- Previous reviewed upstream commit: `2c47a2b69073` (2026-12-21).
- Merge base: `237022d2a42e` (2026-11-23).
- Upstream range: 59 commits from 2026-12-21 to 2026-12-23. The net diff touches 231 files with +20,054 and -1,557 lines.
- Local main has 94 commits since the merge base, including the 11 cherry-picks from the 2026-12-22 review.
- 42 of the 59 upstream commits touch at least one file that local main also changed. Direct cherry-picks conflict widely.
- Candidate fixes were tested with `git cherry-pick --no-commit` in a temporary worktree against main. Three product fixes applied cleanly and are now on main:
  - `6de233ee` as `1953e31d`.
  - `f23e695a` as `12e5b134`, with local follow-up fixes that stop the new Android and iOS canvas waits when canvas creation fails or the artwork is left.
  - `1cc4f765` as `fab0535b`, adapted because local `Input` has no key-held brush sizing. The guard covers Space and R key drags only.
- Two test-only commits, `13ec0df6` and `712c876f`, also applied cleanly and were not taken. `c14d1b9a` applied but calls `set_pen_pressure_scale`, which local main does not have.
- Verification of the applied fixes: Android focused tests `ModelsLeftTest` and `AskUntilTest` passed. The desktop input test `a_second_touch_during_a_key_s_drag` passed. The iOS changes were reviewed but not built on this Linux host.

## Disposition summary

| Disposition | Commits | Meaning |
| --- | ---: | --- |
| BRING | 3 | Applies cleanly to main right now. Self-contained, high-value fix for the current Android tablet app, iPad app or desktop app. |
| BACKPORT | 26 | High-value fix that needs a manual backport because local files moved or the fix depends on upstream-only code. |
| REFERENCE | 6 | Design evidence, tests or regression scenarios for the native HanaCreate crates, or selected history/text work kept for a later port. Do not port the legacy code wholesale. |
| FEATURE | 7 | Product feature to schedule deliberately. Too large or too broad for a migration cherry-pick. |
| LATER | 5 | Valid upstream fix or test improvement that is not on this shortlist. Revisit if the priority changes. |
| SKIP | 12 | Out of scope for HanaCreate product identity or platform direction. |

## What to bring now: 3 clean cherry-picks

All three applied cleanly with `git cherry-pick --no-commit` against local `main` and are applied there.

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `6de233ee78a1` | 2026-12-21 | 3 | fix(import): several 3D models brought in at once each come in once | Applied as `1953e31d`. Index-based resume keeps sidecar files with each model and stops an opened model from coming in again. |
| `f23e695aee97` | 2026-12-23 | 4 | fix(history): Undo and Redo light up once an artwork opened again has its undo history, not first at the next stroke | Applied as `12e5b134`. Adds a canvas wait on Android and iOS. Local follow-up fixes stop both waits when canvas creation fails or the artwork is left. |
| `1cc4f76572a3` | 2026-12-22 | 1 | fix(desktop): a second finger down while a key's drag moves, turns or sizes no longer starts it again | Applied as `fab0535b`. Local main has no key-held brush sizing, so the guard checks Space and R key drags only. |

## Backport shortlist

These fixes matter to the current product but conflict with local main or depend on upstream files that HanaCreate does not have.
Adapt them by hand onto the local legacy path, with their tests.
Do not pull in the surrounding upstream refactors.

### Save, gallery and history data safety

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `fe173cc71089` | 2026-12-21 | 29 | fix(desktop): an artwork the system's trash can't take is kept, and deleted for good only when that is chosen | Depends on upstream `trash.rs` from `66fe6145`, also on the backport shortlist. |
| `bcdb234046ec` | 2026-12-21 | 9 | fix(save): a GPU that refuses work gives back no pixels, so a save keeps the last one rather than writing blank layers | High-value save integrity fix. GPU paths conflict with local crates. |
| `ff5b3bcea330` | 2026-12-21 | 3 | fix(save): a save's files are on the disk before they take the last one's place | Small core atomic-save fix. |
| `e46bea6419fd` | 2026-12-21 | 8 | fix(gallery): an artwork or stack is deleted whole or kept whole, and one that couldn't be deleted is told of | Cross-platform gallery safety fix. UI files conflict. |
| `fe6a9a0046e2` | 2026-12-21 | 3 | fix(gallery): a photo read while another artwork is opened is kept in the gallery, never put in its place | Gallery import race; Android and iOS files conflict. |
| `439209f7c0f1` | 2026-12-22 | 6 | fix(history): an undo step names the plugin layers' items and the paint kept off the canvas it gives back, so every step is kept and opened | Depends on #525 off-canvas paint work and #564 history files. |
| `520678f8f951` | 2026-12-22 | 6 | fix(history): a step read back is given its layers' data as undo reaches it, checked, so an artwork with a large vector layer opens without every step's data whole in memory | Reduces open memory for large history. Depends on #564 history format. |
| `e7e5fe7b64c6` | 2026-12-22 | 2 | fix(history): a canvas flipped with an empty vector layer keeps the flip and the steps before it in the saved history | Small saved-history fix; history format conflicts. |
| `a66d9f7fb208` | 2026-12-22 | 24 | perf(open): an artwork opens without waiting for its brushes or its undo history, and one opened only to export or share leaves the history unread (#564) | High-value open speed fix; broad core and Android conflicts. |
| `9e457bd7f79c` | 2026-12-22 | 13 | fix(plugins): a stroke, undo or redo begun while a plugin changes the artwork waits for that step to end instead of being lost | Core plugin concurrency fix; depends on upstream plugin host changes. |
| `f6363c76bf35` | 2026-12-22 | 1 | fix(core): the strokes' timing is kept off the small stacks a session is made on | One-file session threading fix; local stack setup differs. |

### Desktop, Android and iPad fixes

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `99b524b173ba` | 2026-12-22 | 29 | fix(desktop): an artwork open in one ProCraft isn't opened in a second, which saved over it | Core lock plus desktop file. Conflicts with local core and desktop files. |
| `943ccee8ca6f` | 2026-12-22 | 3 | fix(desktop): the artwork open is saved once more as a panic, a sign-out or the interface's lost frames end the app | High-value desktop save safety fix. |
| `781aa85af5c3` | 2026-12-22 | 1 | fix(desktop): shortcuts leave the artwork alone under the Brush Studio and the other pages | Small desktop input guard. |
| `5ff4da520f7d` | 2026-12-22 | 1 | fix(desktop): the time-lapse replay dragged back shows the frame there and plays on, where it jumped or stood still (#637) | One-file desktop playback fix. |
| `d7d77ca2d615` | 2026-12-21 | 4 | fix(android): Home or lock while an artwork opens no longer waits for the GPU to be made | Prevents a stalled open. Core and Android files conflict. |
| `c5be0b7ff4e7` | 2026-12-21 | 8 | fix(touch): a thumb on a slider or panel leaves the other finger's stroke alone | Depends on upstream `JoinedTouch.kt`, which local main does not have. |
| `a7725df42609` | 2026-12-22 | 8 | fix(eyedropper): the loupe stays under the finger while colours are read (#635) | Android, iOS and Pocket changes; conflicts with local files. |
| `617a444ae726` | 2026-12-22 | 14 | fix(text): a handle of the letters chosen, or the caret, is dragged by a finger near it, and text under the keyboard is brought into sight | Broad text input fix across platforms. |
| `2c1a09ea79e7` | 2026-12-22 | 3 | fix(ios): a handle of the letters chosen, or the caret, is dragged by a finger near it, and text under the keyboard is brought into sight | iPad companion to the text handle fix. |
| `6a1edec1a361` | 2026-12-22 | 8 | fix(ipad): a stroke's frames come every refresh: the layer keeps three images, the frames are timed to the display link, and a stroke's line says what its frames waited for the window's image (#633) | Core frame pacing plus iOS; useful reference for display-link timing. |
| `5aa439510c52` | 2026-12-22 | 4 | fix(ipad): leaving an artwork asks its render thread to stop and waits for it off the app's thread, where one still making its canvas held the interface 3.5 s (#633) | Core render teardown plus iOS. |

### Undo, guides and canvas state

| Commit | Date | Files | Change | Note |
| --- | --- | --- | --- | --- |
| `a87670e5ed8d` | 2026-12-21 | 6 | fix: undo and redo with Crop & Resize or the Drawing Guide editor open leave the artwork under them alone | Core history guard; conflicts with local editor state. |
| `31de2802257f` | 2026-12-23 | 11 | fix: keys, menus, pen buttons and plugins leave the artwork under Crop & Resize and the Drawing Guide editor alone, and fingers held there undo again and again | Follow-up to the editor guard; core and desktop files conflict. |
| `9ed1dd4ced85` | 2026-12-23 | 14 | fix: what is done to the artwork with text, Recolor, a transform or an adjustment open keeps that first, as an undo step of its own | Broad core undo behavior fix across Android, desktop and iOS. |
| `fd6f8c3fbafb` | 2026-12-23 | 4 | perf(guides): turning Drawing Assist on or off, and undoing it, draws no layer again | Performance fix across core, engine and GPU. |

## Reference for the native engine rewrite

These commits are not candidates for the legacy path.
Keep them as design evidence, test cases and regression scenarios for `hanacreate-document`, `hanacreate-engine`, `hanacreate-renderer` and `hanacreate-storage`.

- **History file compactness, validation and lazy step data.** `520678f8`, `439209f7`, `3ab8f72a`, `c2766a9c`, `3f30ea88`, `e7e5fe7b`. Covers reading each step's layer data as undo reaches it, reusing hashes and deflating unchanged data, rejecting duplicate or oversized index entries, sharing step pieces during saves, and keeping a flipped canvas's earlier steps. The first three backport entries above also depend on the same history work. Map these goals onto the native package and journal instead of copying the legacy file format.
- **Text layout cache.** `c56fb5a6`, with the lint follow-up `5ba35393`. Keeps the last text layout until its inputs change. Good design evidence for native text measurement and caching.
- **Regression tests worth copying as scenarios.** `3f30ea88` (save-time comparison excludes the first save and alternates kinds), `967c6aa0` (stroke line test draws until the stroke is laid), `c14d1b9a` (brush pressure sizing matches live, replay and reopened artwork). `c14d1b9a` needs `set_pen_pressure_scale`, which local main does not have.

## Product features to schedule

| Area | Commits | Scope |
| --- | --- | --- |
| Guides undo and redo | `c198390a` | 48 files. Makes showing, hiding or editing the guide and changes inside Crop & Resize and the guide editor undo steps. Large core and app change. |
| Held palette swatch menu | `ac816878` | 34 files. A held swatch opens a menu to set it to the current colour or clear it. Includes UI text across languages. |
| Gestures | `810f8a0b` | 20 files. Hold Clear or Reset to leave the tool, Add Frame to duplicate the frame, Color Fill canvas to pick a colour, and drop a colour with the modify button held to keep filling. |
| Eyedropper finger toggle | `dfdfd34b` | 43 files. Another finger's tap switches between picking from the canvas and from the active layer. Broad gesture and UI change. |
| Keyboard shortcuts plugin brush sizing | `4ec54fe4` | 45 files. A plugin lets a pen stroke size the brush by a drag with Shift or Ctrl+Alt, or chosen keys. New plugin plus core and desktop work. |
| Watercolor QR brush blending | `72f0fcc4`, `fd19b8d6` | Follow-up to the ibisPaint QR brush import feature from the 2026-12-22 review. Blends the brush with the paint under it and adds a test. The QR brush feature is not ported. |

## Skip

- **ProCraft Pocket phone app.** `c43794a8` (shared `AppStart` refactor that keeps full Android behavior unchanged and enables Pocket), `c140689c`, `c79c4583`, `c21b4f63`, `bff73406`, `78f7267e`, `97b95706`. HanaCreate has no phone interface and targets tablets first.
- **Plugin store and plugin host work.** `4941c89e`, `75262230`, `dbce3f7d`, `71aafece`, `e7b8967c`. These cover the upstream plugin list, store updates, store jobs, store words and `crates/craft-plugin-host`. They follow upstream product identity and the plugin store work skipped by the 2026-12-22 review.

## Not selected now

- `13ec0df6` and `712c876f` are test-only desktop isolation fixes. Both applied cleanly, but the product fixes took priority.
- `220eb56e` caches plugin slider reads and `52193fec` persists a broken-plugin off state. Both depend on the upstream plugin browse/store files.
- `5ba35393` is the one-line Android lint follow-up to the text layout cache reference.

## Extra pinned commit after this review

- `639301c35efa` (2026-12-24) is `fix(ipad): the held slider's window and a plugin card's fold compile`. It is the upstream main tip after the reviewed `5ba35393`. It was pinned as an extra newer commit so later work can read it in the reference namespace. It is not one of the 59 commits in this review and has no disposition here.

## How this review is recorded

- `tools/refresh-procraft-reference.sh` pins the 42 selected commits under `refs/hanacreate/procraft/commit/<12>`, plus the extra newer commit `639301c35efa` added after this review. Run it to refresh refs. It never merges or checks out anything.
- The latest upstream tag remains `v0.0.9-beta-nightly.20261219.1` (2026-12-19, `b06e51f8`), pinned at `refs/hanacreate/procraft/tag/<tag>`. The latest stable upstream tag remains `v0.0.9-beta` (release commit `f800b66b`, 2026-12-13). These are upstream releases, not HanaCreate releases.
- [HANACREATE_ENGINE_REWRITE_PLAN.md](HANACREATE_ENGINE_REWRITE_PLAN.md) links to this review.
- This document lists every upstream commit in the appendix so a later reader can audit any decision.

## Appendix: all 59 upstream commits

Disposition legend: BRING, BACKPORT, REFERENCE, FEATURE, LATER, SKIP.

| Commit | Date | Area | Disposition | Subject |
| --- | --- | --- | --- | --- |
| `4941c89eb94d` | 2026-12-21 | plugins-v2/store | SKIP | fix(plugins): a plugin store downloads file that doesn't read is never kept, and one kept before is read again |
| `6de233ee78a1` | 2026-12-21 | android-only | BRING | fix(import): several 3D models brought in at once each come in once |
| `72f0fcc4f809` | 2026-12-21 | gpu/engine | FEATURE | fix(import): a Watercolor QR code brush blends with the paint under it when the app reads it itself, not only through its plugin (#627) |
| `75262230e75c` | 2026-12-21 | plugins-v2/store | SKIP | test(plugins): the test of stopped plugin jobs waits for their ends to be told |
| `810f8a0b48f7` | 2026-12-21 | core | FEATURE | feat(gestures): hold Clear or Reset to leave the tool, Add Frame to duplicate the frame, the canvas with Color Fill on to pick a color, and drop a color with the modify button held to keep filling |
| `a87670e5ed8d` | 2026-12-21 | core | BACKPORT | fix: undo and redo with Crop & Resize or the Drawing Guide editor open leave the artwork under them alone |
| `ac816878e2ed` | 2026-12-21 | core | FEATURE | fix(colours): a held palette swatch opens a menu to set it to the current color or clear it, where the hold cleared it at once |
| `bcdb234046ec` | 2026-12-21 | gpu/engine | BACKPORT | fix(save): a GPU that refuses work gives back no pixels, so a save keeps the last one rather than writing blank layers |
| `c5be0b7ff4e7` | 2026-12-21 | android-only | BACKPORT | fix(touch): a thumb on a slider or panel leaves the other finger's stroke alone |
| `d7d77ca2d615` | 2026-12-21 | android-only | BACKPORT | fix(android): Home or lock while an artwork opens no longer waits for the GPU to be made |
| `dbce3f7dc7cf` | 2026-12-21 | plugins-v2/store | SKIP | feat(plugins): installed plugins are updated from the Plugins page, one or all, and searched there; one taken off the plugin list says so, and a version the list calls broken is turned off once |
| `e46bea6419fd` | 2026-12-21 | core | BACKPORT | fix(gallery): an artwork or stack is deleted whole or kept whole, and one that couldn't be deleted is told of |
| `fd19b8d61a10` | 2026-12-21 | gpu/engine | FEATURE | test(plugins): a blending QR code brush drawn through its plugin carries the paint it picks up (#627) |
| `fe173cc71089` | 2026-12-21 | desktop-only | BACKPORT | fix(desktop): an artwork the system's trash can't take is kept, and deleted for good only when that is chosen |
| `fe6a9a0046e2` | 2026-12-21 | core | BACKPORT | fix(gallery): a photo read while another artwork is opened is kept in the gallery, never put in its place |
| `ff5b3bcea330` | 2026-12-21 | core | BACKPORT | fix(save): a save's files are on the disk before they take the last one's place |
| `13ec0df628eb` | 2026-12-22 | desktop-only | LATER | test(desktop): a test's pen no longer makes the mouse of the tests beside it a pen's |
| `1cc4f76572a3` | 2026-12-22 | desktop-only | BRING | fix(desktop): a second finger down while a key's drag moves, turns or sizes no longer starts it again |
| `220eb56e2b8b` | 2026-12-22 | plugins-v2/store | LATER | perf(plugins): a plugin's slider no longer reads the plugins and the store's files again at every step, only a plugin turned on or off, installed or removed does |
| `2c1a09ea79e7` | 2026-12-22 | core | BACKPORT | fix(ios): a handle of the letters chosen, or the caret, is dragged by a finger near it, and text under the keyboard is brought into sight |
| `3ab8f72a400b` | 2026-12-22 | core | REFERENCE | fix(history): data a step leaves as it is carries its hash, a step's own layer data and a cropped canvas's are kept deflated, and an index that names a step twice or a file that says too much of itself is not read |
| `3f30ea886780` | 2026-12-22 | core | REFERENCE | test(history): the save time comparison leaves a run's first save out and the two kinds take turns in going first |
| `439209f7c0f1` | 2026-12-22 | core | BACKPORT | fix(history): an undo step names the plugin layers' items and the paint kept off the canvas it gives back, so every step is kept and opened |
| `4ec54fe4c00f` | 2026-12-22 | plugins-v2/store | FEATURE | feat(plugins): Keyboard shortcuts sizes the brush by a drag with Shift, or Ctrl and Alt, held, or the keys you choose |
| `520678f8f951` | 2026-12-22 | core | BACKPORT | fix(history): a step read back is given its layers' data as undo reaches it, checked, so an artwork with a large vector layer opens without every step's data whole in memory |
| `52193fec3340` | 2026-12-22 | plugins-v2/store | LATER | fix(plugins): a plugin the list calls broken is off before any plugin starts on Android, and counts as done only once its being off is kept, so a kill between never brings it back without a word |
| `5aa439510c52` | 2026-12-22 | core | BACKPORT | fix(ipad): leaving an artwork asks its render thread to stop and waits for it off the app's thread, where one still making its canvas held the interface 3.5 s (#633) |
| `5ff4da520f7d` | 2026-12-22 | desktop-only | BACKPORT | fix(desktop): the time-lapse replay dragged back shows the frame there and plays on, where it jumped or stood still (#637) |
| `617a444ae726` | 2026-12-22 | core | BACKPORT | fix(text): a handle of the letters chosen, or the caret, is dragged by a finger near it, and text under the keyboard is brought into sight |
| `6a1edec1a361` | 2026-12-22 | core | BACKPORT | fix(ipad): a stroke's frames come every refresh: the layer keeps three images, the frames are timed to the display link, and a stroke's line says what its frames waited for the window's image (#633) |
| `712c876f1bd9` | 2026-12-22 | desktop-only | LATER | test(desktop): the tests keep to a folder of their own, not the installed app's settings, brushes and palettes |
| `71aafece20a4` | 2026-12-22 | desktop-only | SKIP | fix(desktop): a plugin store job that breaks off ends its Checking, Downloading or Updating and says so, and one bad picture no longer stops the rest |
| `781aa85af5c3` | 2026-12-22 | desktop-only | BACKPORT | fix(desktop): shortcuts leave the artwork alone under the Brush Studio and the other pages |
| `78f7267e76ca` | 2026-12-22 | android-only | SKIP | fix(pocket): the brush library is kept as it changes and as the app goes away, with a name typed in the studio |
| `943ccee8ca6f` | 2026-12-22 | desktop-only | BACKPORT | fix(desktop): the artwork open is saved once more as a panic, a sign-out or the interface's lost frames end the app |
| `967c6aa08c5d` | 2026-12-22 | core | REFERENCE | test(core): the stroke line's test draws until the stroke is laid |
| `97b957063c8b` | 2026-12-22 | android-only | SKIP | fix(pocket): a long name in a row of a sheet ends in dots instead of being cut |
| `99b524b173ba` | 2026-12-22 | desktop-only | BACKPORT | fix(desktop): an artwork open in one ProCraft isn't opened in a second, which saved over it |
| `9e457bd7f79c` | 2026-12-22 | core | BACKPORT | fix(plugins): a stroke, undo or redo begun while a plugin changes the artwork waits for that step to end instead of being lost |
| `a66d9f7fb208` | 2026-12-22 | core | BACKPORT | perf(open): an artwork opens without waiting for its brushes or its undo history, and one opened only to export or share leaves the history unread (#564) |
| `a7725df42609` | 2026-12-22 | android-only | BACKPORT | fix(eyedropper): the loupe stays under the finger while colours are read (#635) |
| `bff734062696` | 2026-12-22 | android-only | SKIP | fix(pocket): leaving while a plugin's action or filter runs no longer ends the app, nor leaves a filter open unseen |
| `c140689c7610` | 2026-12-22 | android-only | SKIP | fix(pocket): a touch that fails is let go instead of ending the app |
| `c14d1b9a96ba` | 2026-12-22 | core | REFERENCE | test(brush studio): a pen's stroke is sized by its pressure alike live, laid again and reopened, and a finger's keeps its whole size (#642) |
| `c198390a1179` | 2026-12-22 | core | FEATURE | feat(guides): undo and redo step through the changes inside Crop & Resize and the Drawing Guide editor, and showing, hiding or editing the guide is an undo step of the artwork |
| `c21b4f637116` | 2026-12-22 | android-only | SKIP | fix(pocket): a phone without a file or photo picker no longer ends the app at Import |
| `c2766a9c032b` | 2026-12-22 | core | REFERENCE | perf(history): a save's look at the history shares each step's list of pieces instead of copying it with the session held |
| `c43794a8a7fc` | 2026-12-22 | android-only | SKIP | fix(pocket): starts by how the last runs' graphics ended and trims its memory, as the full interface does |
| `c56fb5a6813b` | 2026-12-22 | core | REFERENCE | perf(text): the last text laid out is kept for the next to ask, until anything it depends on changes |
| `c79c45833433` | 2026-12-22 | android-only | SKIP | fix(pocket): a layer's opacity dragged is one undo step, not one a move |
| `dfdfd34b79e5` | 2026-12-22 | core | FEATURE | feat(eyedropper): another finger's tap switches between picking from the canvas and from the active layer (discord) |
| `e7b8967cc2fc` | 2026-12-22 | plugins-v2/store | SKIP | feat(i18n): the plugin store's words in all 27 languages |
| `e7e5fe7b64c6` | 2026-12-22 | core | BACKPORT | fix(history): a canvas flipped with an empty vector layer keeps the flip and the steps before it in the saved history |
| `f6363c76bf35` | 2026-12-22 | core | BACKPORT | fix(core): the strokes' timing is kept off the small stacks a session is made on |
| `31de2802257f` | 2026-12-23 | core | BACKPORT | fix: keys, menus, pen buttons and plugins leave the artwork under Crop & Resize and the Drawing Guide editor alone, and fingers held there undo again and again |
| `5ba35393c885` | 2026-12-23 | core | LATER | style(text): the last text laid out is a const thread local on Android's lint too |
| `9ed1dd4ced85` | 2026-12-23 | core | BACKPORT | fix: what is done to the artwork with text, Recolor, a transform or an adjustment open keeps that first, as an undo step of its own |
| `f23e695aee97` | 2026-12-23 | android-only | BRING | fix(history): Undo and Redo light up once an artwork opened again has its undo history, not first at the next stroke |
| `fd6f8c3fbafb` | 2026-12-23 | gpu/engine | BACKPORT | perf(guides): turning Drawing Assist on or off, and undoing it, draws no layer again |
