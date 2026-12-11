# Procreate evidence toolkit

`toolkit.py` is the one entry point for Procreate 5.4.8 static analysis. It reads a supplied IPA,
writes an SQLite database and a Markdown note, builds a fixture manifest, extracts fixtures for a
local test run, and verifies an IPA against that manifest. It copies no app content into the
repository.

## REA workflow

1. `analyze` the IPA once. This records the artifact hashes, version, container markers, brush
   corpus, texture bundle and findings with a confidence label.
2. `summary`, `sql` and `findings` answer later questions from the database without reopening the
   1.0 GB IPA.
3. `fixtures` writes `fixtures.json`. Commit that manifest. The preset and texture bytes stay
   outside the repository.
4. `extract` copies the fixtures into a cache or test directory when an importer test needs the
   real bytes.
5. `verify` proves that a supplied IPA still matches the manifest and that every `.brush` is a ZIP
   with a `Brush.archive` NSKeyedArchiver plist, the recorded object count and a thumbnail.

## Commands

    python3 tools/procreate/toolkit.py analyze \
      --ipa <path to Procreate 5.4.8 IPA> \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite \
      --markdown docs/PROCREATE_548_EVIDENCE.md

    python3 tools/procreate/toolkit.py summary \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite

    python3 tools/procreate/toolkit.py sql \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite \
      --query 'SELECT marker, count FROM markers ORDER BY count DESC'

    python3 tools/procreate/toolkit.py fixtures \
      --ipa <path to Procreate 5.4.8 IPA> \
      --manifest tools/procreate/fixtures.json

    python3 tools/procreate/toolkit.py extract \
      --ipa <path to Procreate 5.4.8 IPA> \
      --output /tmp/procreate-fixtures \
      --manifest /tmp/procreate-fixtures/manifest.json

    python3 tools/procreate/toolkit.py verify \
      --ipa <path to Procreate 5.4.8 IPA> \
      --manifest tools/procreate/fixtures.json

The `analyze` run takes about 15 seconds for the 1.0 GB 5.4.8 IPA on this host. `fixtures` reads
the 394 presets and lists the texture bundle; it does not hash the 825 MB of texture bytes.

## Legacy entry point

`analyze.py` remains the implementation behind `toolkit.py analyze`. Use it directly only when a
caller needs the old single-command form.

## Run

    python3 tools/procreate/analyze.py \
      --ipa <path to Procreate 5.4.8 IPA> \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite \
      --markdown docs/PROCREATE_548_EVIDENCE.md

The run takes about 15 seconds for the 1.0 GB 5.4.8 IPA on this host. It prints a JSON summary.
No third-party Python package is needed.

## What it records

| Table | Contents |
|---|---|
| `artifacts` | SHA-256 and byte size of the IPA and its executable. |
| `app` | Bundle identity, version, minimum iOS, Mach-O type and encryption state. |
| `members` | Every archive member with size and CRC. |
| `inventory`, `extensions` | Counts and bytes by top-level path and file type. |
| `markers` | Count and first offset of container strings in the executable. |
| `brushes` | Every `.brush` preset, its nested archive, plist archiver and thumbnail size. |
| `brush_classes` | The `NSKeyedArchiver` classes the presets use, with counts. |
| `textures` | The brush texture bundle file list. |
| `findings` | One conclusion per row with a confidence and its evidence. |

The Markdown note is generated from those tables. Edit the tables, not the note.

## Fixture policy

The presets and textures are Procreate content and are not redistributable. They stay outside the
repository. A test that needs them must take the IPA path from an operator and skip when it is
absent. The committed artifacts are the tool, the database and the note.

## Limits

The tool reports markers, not a parser. A marker in the executable does not prove a field layout,
and no Procreate document is opened. Treat `findings` rows labelled `unknown` as open work.
