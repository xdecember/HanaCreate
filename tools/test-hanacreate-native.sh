#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

cargo fmt --all -- --check
CRATES="-p hanacreate-document -p hanacreate-bridge -p hanacreate-engine -p hanacreate-session -p hanacreate-renderer -p hanacreate-storage"
cargo test --locked $CRATES
cargo clippy --locked $CRATES --all-targets -- -D warnings
bash -n tools/test-hanacreate-native.sh tools/test-hanacreate-document.sh tools/test-startup-preload-policy.sh tools/test-hanacreate-standard-paint.sh tools/refresh-procraft-reference.sh tools/sync-hanaveronica.sh
tools/sync-hanaveronica.sh --check

git diff --check

if [[ -n "${HANAVERONICA_ROOT:-}" ]]; then
  cargo test --manifest-path "$HANAVERONICA_ROOT/Cargo.toml" --locked -p hanacreate-format
  cargo clippy --manifest-path "$HANAVERONICA_ROOT/Cargo.toml" --locked -p hanacreate-format --all-targets -- -D warnings
fi
