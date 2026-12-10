#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"

cargo fmt --package hanacreate-document -- --check
cargo test -p hanacreate-document
cargo clippy -p hanacreate-document --all-targets -- -D warnings
