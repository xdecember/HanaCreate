#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

rustfmt --edition 2024 --check \
  crates/hanacreate-document/src/lib.rs \
  crates/hanacreate-engine/src/lib.rs \
  crates/hanacreate-renderer/src/lib.rs \
  crates/hanacreate-storage/src/lib.rs \
  crates/hanacreate-storage/src/sqlite.rs \
  crates/hanacreate-storage/examples/storage_bakeoff.rs \
  crates/hanacreate-engine/tests/native_standard_paint.rs \
  crates/hanacreate-session/src/lib.rs \
  crates/hanacreate-renderer/tests/gpu_stamp.rs \
  crates/hanacreate-bridge/src/lib.rs

cargo test --locked \
  -p hanacreate-document \
  -p hanacreate-engine \
  -p hanacreate-session \
  -p hanacreate-renderer \
  -p hanacreate-storage

cargo test --locked -p hanacreate-bridge

git diff --check
