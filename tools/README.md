# Evidence toolkits

Each shipped app has a toolkit under `tools/`. The Python driver differs per app. The byte
check and the ZIP check are shared.

| Toolkit | Target | Container | Entry point |
|---|---|---|---|
| `tools/procreate` | Procreate 5.4.8 for iPad | IPA (ZIP) | `toolkit.py` |
| `tools/clipstudio` | Clip Studio Paint 5.1.4 for Android | APK (ZIP) | `toolkit.py` |

## Shared parts

`tools/verify` is the Rust binary `archive-verify`. It reads the ZIP directory, hashes the whole
container, then reads one member at a time and compares its size and SHA-256 against the manifest.
It accepts `--archive`, `--apk` or `--ipa`, so it works on any ZIP container.

`tools/zipcheck.zig` is the Zig binary. It reads the end-of-central-directory record, the central
directory and each local header. It reports the entry count, the stored and deflated counts,
duplicate names and data ranges outside the file. It does not decompress or hash bytes.

Each toolkit builds the two binaries on demand into `target/`, which is not committed. A toolkit
only needs its own Python code, its manifest and its database.

## What differs per app

The archive reader and the structure checks are app-specific:

- Procreate: reads `Payload/Procreate.app`, the Mach-O binaries, the plists, the localizations,
  the asset catalogs and the brush corpus. The structure checks parse each nested `.brush`
  `NSKeyedArchiver` plist and the executable header.
- Clip Studio Paint: reads the binary `AndroidManifest.xml`, both DEX headers, the ELF libraries
  and the four nested asset ZIPs. The structure checks parse the manifest, the DEX headers and the
  nested bundles.

## Findings self-check

`tools/findings_audit.py` reads every findings statement back and checks the concrete claims
against the database rows. A path under an archive root must match a member, a suffix of one or a
glob over them. A count such as `394 presets` must equal the row count for that noun. A 64-hex
string must be a stored hash. A claim with no row fails the run.

`analyze` runs the check before it commits, so a wrong statement stops the database and the note.
`toolkit.py audit --sqlite <database>` runs the same check on an existing database.

## Common commands

`analyze` writes the database and the note. `summary`, `sql` and `findings` read the database.
`fixtures` writes the member manifest with a SHA-256 per member. `extract` copies one group of
members. `verify` runs the Rust byte check, the Zig container check and the Python structure
checks.

Set `ZIG` when the `zig` name on `PATH` is a wrapper that does not answer `version`. Set
`PROCREATE_VERIFY` or `CLIPSTUDIO_VERIFY` to use a verifier at another path.

## Adding a third target

Copy a toolkit, keep `toolkit.py`, the manifest shape and the verify flow, and write a new
`analyze.py` for the archive. The byte check and the ZIP check need no change.
