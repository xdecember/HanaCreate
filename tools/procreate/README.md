# Procreate evidence tool

`analyze.py` turns a supplied Procreate IPA into measured facts. It reads the file, writes an
SQLite database and a Markdown note, and copies no app content.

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
