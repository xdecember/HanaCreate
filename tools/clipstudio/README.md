# Clip Studio Paint evidence toolkit

`toolkit.py` is the entry point for Clip Studio Paint Android static analysis. It reads a supplied
APK, writes an SQLite database and a Markdown note, builds a member manifest, extracts members for
a local test run, and verifies an APK against that manifest. It copies no app content into the
repository.

This toolkit is separate from `tools/procreate`, which reads an IPA. The container differs: an APK
has a binary Android manifest, two DEX files, native libraries and four nested asset bundles. The
verify flow is the same in both toolkits. See `tools/README.md` for the shared byte and ZIP checks.

## REA workflow

1. `manifest` parses the binary `AndroidManifest.xml` and prints package, version, SDK range,
   permissions, components and signing-block pairs. Run it first for identity or permission
   questions.
2. `analyze` records the artifact hashes, DEX headers, every native library header, the four asset
   bundles, the engine markers and the findings with a confidence label. It then audits every
   findings statement against the rows and refuses to commit when a path, count or hash has no row
   behind it.
3. `summary`, `sql` and `findings` answer later questions from the database without reopening the
   357 MB APK.
4. `fixtures` writes `fixtures.json` with the group and SHA-256 of every member. Commit that
   manifest. The APK bytes stay outside the repository.
5. `extract` copies one group (`native`, `dex`, `asset-bundle` and so on) into a cache or test
   directory when a test needs the real bytes.
6. `verify` runs three checks. The Rust verifier hashes the APK and every member. The Zig checker
   reads the ZIP directory and local headers. The Python code parses the binary manifest, both DEX
   headers and the four nested bundles. One changed byte cannot pass.

## Commands

    python3 tools/clipstudio/toolkit.py manifest --apk <path to base.apk>

    python3 tools/clipstudio/toolkit.py analyze \
      --apk <path to base.apk> \
      --sqlite ../Databases/clipstudio-5.1.4-evidence.sqlite \
      --markdown docs/CLIPSTUDIO_ANDROID_EVIDENCE.md

    python3 tools/clipstudio/toolkit.py summary \
      --sqlite ../Databases/clipstudio-5.1.4-evidence.sqlite

    python3 tools/clipstudio/toolkit.py sql \
      --sqlite ../Databases/clipstudio-5.1.4-evidence.sqlite \
      --query 'SELECT path, bytes FROM native_libs ORDER BY bytes DESC LIMIT 10'

    python3 tools/clipstudio/toolkit.py audit \
      --sqlite ../Databases/clipstudio-5.1.4-evidence.sqlite

    python3 tools/clipstudio/toolkit.py fixtures \
      --apk <path to base.apk> \
      --manifest tools/clipstudio/fixtures.json

    python3 tools/clipstudio/toolkit.py extract \
      --apk <path to base.apk> \
      --output /tmp/clipstudio-native \
      --only native

    python3 tools/clipstudio/toolkit.py verify \
      --apk <path to base.apk> \
      --manifest tools/clipstudio/fixtures.json \
      --sqlite /tmp/clipstudio-verify.sqlite

    python3 tools/clipstudio/toolkit.py zipcheck --apk <path to base.apk>

    python3 tools/clipstudio/toolkit.py schema \\
      --sut 'Resources/Brushset/**/*.sut' \\
      --sqlite ../Databases/clipstudio-sut-brush-schema.sqlite \\
      --markdown docs/CLIPSTUDIO_SUT_BRUSH_SCHEMA.md

`fixtures` reads the whole 357 MB APK. `verify` reads it twice, once for the container hash and
once for the members. Memory stays bounded by the largest member, the 195 MB engine library.

## Findings audit

`audit` re-checks an existing database. It fails with exit 1 and one message per bad claim when a
statement names a path that is not a member path, a count that differs from the rows, or a hash
that no row stores. The audit runs inside `analyze` too, before the commit.

## Verify paths

`tools/verify` is the shared Rust binary `archive-verify`. It reads the ZIP directory, hashes the
container, then decompresses one member at a time and checks its size and SHA-256. With `--sqlite`
it writes one row per member. It prints a JSON summary.

`tools/zipcheck.zig` is the shared Zig binary. It reads the container only. It does not decompress
or hash file bytes.

`toolkit.py` runs the Rust binary with `--check-apk-hash`, then the Zig binary, then the structure
checks. It prints one JSON summary and returns 1 when a check fails. Use `--no-zig` only when no Zig
compiler is available.

The toolkit builds both binaries when they are missing or older than their source. It finds a Zig
compiler through `ZIG`, `PROCREATE_ZIG` or `PATH`, then looks under `/host/alpine/opt/zig/*/zig`.
Set `CLIPSTUDIO_VERIFY` to use a verifier at another path. The Zig build uses the host architecture,
`-mcpu=generic` and libc. On this host the default native codegen exits with SIGILL, so the build
passes `-mcpu=generic`.

The Rust tool can be run alone:

    cargo run --release -p archive-verify -- \
      --apk <path to base.apk> \
      --manifest tools/clipstudio/fixtures.json \
      --sqlite /tmp/clipstudio-verify.sqlite \
      --check-apk-hash

## What it records

| Table | Contents |
|---|---|
| `artifacts` | SHA-256 and byte size of the APK, the binary manifest and the engine library. |
| `app` | Package, version, versionCode, SDK range, permissions, component counts, signature scheme. |
| `members` | Every archive member with size and CRC. |
| `inventory`, `extensions` | Counts and bytes by top-level path and file type. |
| `native_libs` | Every `.so` with ELF class, machine, type, section count and SHA-256. |
| `dex` | Both DEX headers: version, class, method and string counts. |
| `asset_bundles` | The four nested ZIPs: entries, uncompressed bytes, top extensions, SHA-256. |
| `signing_block` | The APK signing block pairs, such as v2 or v3.1, with their sizes. |
| `markers` | Count and first offset of engine strings. |
| `findings` | One conclusion per row with a confidence and its evidence. |

The Markdown note is generated from those tables. Edit the tables, not the note.

## Fixture policy

Clip Studio Paint content, including the engine library and the settings and material bundles, is
not redistributable. It stays outside the repository. A test that needs it takes the APK path from
an operator and skips when the path is absent. The committed artifacts are the tool, the manifest,
the database and the note.

## Limits

The tool reports a header and a marker, not a schema. A marker in the engine does not prove a file
layout, and no `.clip` document is opened. No disassembly runs, so function names, effect ABI and
the plugin entry point stay unknown. Treat `findings` rows labelled `unknown` as open work.
