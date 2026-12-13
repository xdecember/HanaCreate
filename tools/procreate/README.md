# Procreate evidence toolkit

`toolkit.py` is the entry point for Procreate 5.4.8 static analysis. It reads a supplied IPA,
writes an SQLite database and a Markdown note, builds a member manifest, extracts members for a
local test run, and verifies an IPA against that manifest. It copies no app content into the
repository.

The toolkit reads the whole app bundle: the Mach-O binaries, the plists, the localizations, the
resource bundles and the compiled asset catalogs. The brush corpus is one part of that inventory.
`tools/clipstudio` reads an Android APK with the same verify flow. See `tools/README.md` for the
shared byte and ZIP checks.

## REA workflow

1. `analyze` records the artifact hashes, version, the binary inventory, the resource bundles, the
   container markers, the brush corpus, the texture bundle and the findings with a confidence
   label. It then audits every findings statement against the rows and refuses to commit when a
   path, count or hash has no row behind it.
2. `summary`, `sql` and `findings` answer later questions from the database without reopening the
   1.0 GB IPA.
3. `fixtures` writes `fixtures.json` with the group and SHA-256 of every member. Commit that
   manifest. The app bytes stay outside the repository.
4. `extract` copies a group (`brush`, `texture`, `binary`, `plist` and so on) when a test or an
   importer needs the real bytes.
5. `verify` runs three checks in one command. The Rust verifier hashes the IPA and every member.
   The Zig checker reads the ZIP directory and local headers. The Python code parses the executable
   header, every plist and each nested `.brush` archive. A changed texture cannot pass.

## Commands

    python3 tools/procreate/toolkit.py analyze \
      --ipa <path to Procreate 5.4.8 IPA> \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite \
      --markdown docs/PROCREATE_548_EVIDENCE.md

    python3 tools/procreate/toolkit.py summary \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite

    python3 tools/procreate/toolkit.py sql \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite \
      --query 'SELECT path, bytes FROM binaries ORDER BY bytes DESC'

    python3 tools/procreate/toolkit.py schema \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite \
      --limit 40

    python3 tools/procreate/toolkit.py audit \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite

    python3 tools/procreate/toolkit.py fixtures \
      --ipa <path to Procreate 5.4.8 IPA> \
      --manifest tools/procreate/fixtures.json

    python3 tools/procreate/toolkit.py extract \
      --ipa <path to Procreate 5.4.8 IPA> \
      --output /tmp/procreate-fixtures \
      --only brush

    python3 tools/procreate/toolkit.py verify \
      --ipa <path to Procreate 5.4.8 IPA> \
      --manifest tools/procreate/fixtures.json \
      --sqlite /tmp/procreate-verify.sqlite

    python3 tools/procreate/toolkit.py zipcheck \
      --ipa <path to Procreate 5.4.8 IPA>

`analyze` takes about 15 seconds for the 1.0 GB IPA on this host. `fixtures` hashes every member,
so it takes about half a minute. One `verify` run reads the 1.0 GB container and its members;
memory stays bounded by the largest texture, under 4 MB.

## Verify paths

`tools/verify` is the shared Rust binary `archive-verify`. It reads the IPA ZIP directory, hashes
the container, then decompresses one member at a time and checks its size and SHA-256. With
`--sqlite` it writes one row per file. It accepts `--archive`, `--apk` and `--ipa`.

`tools/zipcheck.zig` is the shared Zig binary. It reads the end-of-central-directory record, the
central directory and each local header. It reports the entry count, the stored and deflated
counts, duplicate names and data ranges outside the file. It does not decompress or hash bytes.

`toolkit.py` runs the Rust binary with `--check-archive-hash`, then the Zig binary, then the
structure checks. It prints one JSON summary and returns 1 when a check fails. Use `--no-zig` only
when no Zig compiler is available.

The toolkit builds both binaries when they are missing or older than their source. It finds a Zig
compiler through `ZIG`, `PROCREATE_ZIG` or `PATH`, then looks under `/host/alpine/opt/zig/*/zig`.
Set `PROCREATE_VERIFY` to use a verifier at another path.

The Rust tool can be run alone:

    cargo run --release -p archive-verify -- \
      --ipa <path to Procreate 5.4.8 IPA> \
      --manifest tools/procreate/fixtures.json \
      --sqlite /tmp/procreate-verify.sqlite \
      --check-archive-hash

## Findings audit

`audit` re-checks an existing database. It fails with exit 1 and one message per bad claim when a
statement names a path that is not a member path, a count that differs from the rows, or a hash
that no row stores. The audit runs inside `analyze` too, before the commit.

## Manifest shape

`fixtures.json` holds one `archive` object with the IPA hash and bundle identity, one `members`
array with a path, size, SHA-256 and group per file, and a `brushes` array with the archived object
count and thumbnail size each preset needs for its structure check. The shape matches the shared
verifier and the Clip Studio manifest.

## What it records

| Table | Contents |
|---|---|
| `artifacts` | SHA-256 and byte size of the IPA, the executable and `Info.plist`. |
| `app` | Bundle identity, version, minimum iOS, Mach-O type and encryption state. |
| `members` | Every archive member with size and CRC. |
| `inventory`, `extensions` | Counts and bytes by top-level path and file type. |
| `binaries` | Every Mach-O binary with CPU type, file type, load commands, sections, symbol count and encryption. |
| `dylibs` | Every linked library, with the number of binaries that import it. |
| `bundles` | Every resource bundle with its file count and bytes. |
| `plists` | Every plist with its size, SHA-256 and format. |
| `localizations` | Every `.lproj` with file, `.strings` and byte counts. |
| `asset_catalogs` | Every compiled asset catalog with its SHA-256. |
| `markers` | Count and first offset of container strings in the executable. |
| `brushes` | Every `.brush` preset, its nested archive, plist archiver and thumbnail size. |
| `brush_classes` | The `NSKeyedArchiver` classes the presets use, with counts. |
| `brush_schema` | Every key path in the archived brush graph with its types, preset count, occurrences, numeric range and a sample. `distinct_values` counts distinct sample texts with no cap; texts over 60 characters are cut. |
| `textures` | The brush texture bundle file list. |
| `findings` | One conclusion per row with a confidence and its evidence. |

The Markdown note is generated from those tables. Edit the tables, not the note.

## Conformance test

`crates/engine/src/brushfile.rs` reads brush files. A test there reads every preset in the app
image through that reader, then checks the key paths against `brush_schema`. It prints the
top-level paths that no control carries. It fails on a path the database does not hold, a path no
preset holds, or a preset the reader refuses. It skips when the image is absent.

    cargo test -p procraft-engine presets_agree -- --nocapture

The expected paths are in `crates/engine/tests/data/procreate_brush_paths.txt`. Run this from the
repository root to write that file again:

    python3 - <<'PY' > crates/engine/tests/data/procreate_brush_paths.txt
    import sqlite3
    db = sqlite3.connect("file:../Databases/procreate-5.4.8-evidence.sqlite?mode=ro", uri=True)
    print("# Procreate 5.4.8 brush key paths, one per line, from brush_schema.")
    print("# Image SHA-256 fb7dfa185a7e743c84cc2eb7d146b8779741854a9d35d96705a4453cda9dd080.")
    for (path,) in db.execute("select path from brush_schema order by path"):
        print(path)
    PY

## Fixture policy

The presets and textures are Procreate content and are not redistributable. They stay outside the
repository. A test that needs them takes the IPA path from an operator and skips when the path is
absent. The committed artifacts are the tool, the manifest, the database and the note.

## Limits

The tool reports a header and a marker, not a schema. A marker in the executable does not prove a
field layout, and no Procreate document is opened. No disassembly runs, so function names, Swift
metadata and entitlements stay unknown. Treat `findings` rows labelled `unknown` as open work.
