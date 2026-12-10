#!/usr/bin/env sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
ZIG=${ZIG:-zig}
NM=${NM:-nm}
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM

cd "$ROOT"
"$ZIG" fmt --check crates/core/zig/preload_policy.zig
"$ZIG" test -mcpu=generic crates/core/zig/preload_policy.zig
"$ZIG" build-lib -static -O ReleaseSafe -target aarch64-linux-android.26 \
    -femit-bin="$TMP/libhanacreate_preload_policy_arm64.a" crates/core/zig/preload_policy.zig
"$ZIG" build-lib -static -O ReleaseSafe -target x86_64-linux-android.26 \
    -femit-bin="$TMP/libhanacreate_preload_policy_x86_64.a" crates/core/zig/preload_policy.zig
"$NM" -g "$TMP/libhanacreate_preload_policy_arm64.a" | grep -q hanacreate_preload_memory_admitted
"$NM" -g "$TMP/libhanacreate_preload_policy_x86_64.a" | grep -q hanacreate_preload_memory_admitted
