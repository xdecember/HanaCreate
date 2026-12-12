# Compatibility corpus

Status: 2026-12-11. This file names the documents that back each compatibility claim. A claim
without a sample here is a design intention, not a tested behaviour.

## Rule

A compatibility statement must name its samples and the feature they exercise. Two documents with
Normal blend and no masks cannot support a claim about blend modes, masks, animation or a whole
format. Add a sample before widening a claim, and add its row here in the same change.

## Clip Studio Paint `.clip`

| Sample | Canvas | Layers | Content | Limits |
|---|---|---|---|---|
| `Illustration1.clip` | 2280 × 3450 at 300 DPI | 47 | 45 pixel sources, all Normal blend | One V1 time-lapse record over 11 blobs (565,314,008 decoded bytes), not decoded. |
| `Illustration2.clip` | 4961 × 7016 at 600 DPI | 5 | 723 vector strokes, one V2 time-lapse record (12 PNG snapshots) | V2 frames are imported as JPEG without original timing. Vector records are preserved, not editable. |

Both samples use Normal on every layer and contain no masks or animation tracks.

Samples still needed before these claims can be made:

- non-Normal blend modes, including Glow Dodge, Add (Glow) and Brightness;
- layer masks and clipping;
- animation tracks;
- a second V1 time-lapse writer, to test the record layout beyond one sequence value;
- a small document, to keep the test fast.

The Clip Studio Paint Android package (`Databases/base.apk`, Galaxy Store build) is evidence of app
behaviour and shipped strings. It is not format evidence. `.clip` layout questions are answered
from documents, not from the 195 MB native library. The package identity, member hashes and
findings are recorded by `tools/clipstudio/` and verified against `tools/clipstudio/fixtures.json`;
see [`CLIPSTUDIO_ANDROID_EVIDENCE.md`](CLIPSTUDIO_ANDROID_EVIDENCE.md).

## Procreate

The Procreate 5.4.8 IPA supplies a brush and texture corpus. See
[`PROCREATE_548_EVIDENCE.md`](PROCREATE_548_EVIDENCE.md) and `tools/procreate/`.

| Asset | Count | Use |
|---|---|---|
| `.brush` presets | 394 | Import fixtures for brush parameters and archived brush curves. |
| Brush texture files | 1097 | Grain, shape and roll parameter coverage. Each file has a recorded SHA-256 that the streaming verifier checks. |

The manifest also covers the executable, the four Mach-O binaries, the plists, the compiled asset
catalogs and the localizations, so one verify run checks 1.1 GB of app bytes.

No `.procreate` document sample exists yet. The container, tile and time-lapse layout is therefore
unverified, even though the executable is readable and contains the expected markers.
