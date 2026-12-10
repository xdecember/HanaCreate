# Vendored HanaVeronica crates

HanaCreate reads `.hanacreate` packages through these two crates, copied byte for byte from
[HanaVeronica](../../../Projects/HanaVeronica) at the commit recorded in `PIN`.

HanaVeronica remains the development home. `hanacreate-format` is edited, tested and versioned
there. This directory is a generated snapshot, so nothing here is edited by hand. A change made
here is lost at the next sync, and `tools/sync-hanaveronica.sh --check` fails the build when the
snapshot drifts from what the last sync wrote.

## Sync

    tools/sync-hanaveronica.sh --from ~/Projects/HanaVeronica
    tools/sync-hanaveronica.sh --check

`--from` defaults to `$HANAVERONICA_ROOT`, then `~/Projects/HanaVeronica`. The script copies only
`crates/hv-identity` and `crates/hanacreate-format`, rewrites `PIN` with the source commit and one
SHA-256 per copied file, and writes no other file. `--check` recomputes those digests and reports
added, missing or changed files without needing the HanaVeronica checkout.

## Ownership boundary

`hv-identity` owns SHA-256 object identity. `hanacreate-format` owns the HNCREAT1 envelope: header,
manifest bytes, object index, codecs and verified reads. It knows nothing about layers, tiles,
brushes, canvas units, save generations or UI.

HanaCreate owns those: `hanacreate-document` owns document meaning, and `hanacreate-storage` owns
the manifest schema, object packing, generation history and atomic publication.

HanaVeronica's `hv-format`, HVS Archive, `hv-store` and `hv-repository` are not vendored and stay
out of the document path. They carry Unix-only file APIs, BLAKE2b object identity and repository
transaction assumptions that a painting document does not want.

## License

The HanaVeronica workspace is `UNLICENSED` today, so these crates cannot ship in a public HanaCreate
build until the owner sets a license. The plan is for HanaCreate to take ownership of the format
crate under MIT OR Apache-2.0 once the format stops changing, with HanaVeronica keeping the
research copy.
