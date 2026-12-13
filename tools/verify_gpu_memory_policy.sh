#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

if rg -n 'LAYERS_ON_GPU|LAYERS_ON_SHARED_GPU_LEAST|fn layers_on_gpu' desktop/src/main.rs; then
  echo 'obsolete fixed desktop GPU-memory policy remains' >&2
  exit 1
fi

# Desktop must not invent a GPU budget from adapter class or system RAM.
if ! rg -q 'gpu_memory_cap_bytes: None' desktop/src/main.rs; then
  echo 'desktop must represent unavailable global GPU budget as unknown' >&2
  exit 1
fi
if ! rg -q 'limits\.max_buffer_size' desktop/src/main.rs || ! rg -q 'limits\.max_storage_buffer_binding_size' desktop/src/main.rs; then
  echo 'desktop must report actual wgpu device allocation limits' >&2
  exit 1
fi

# The managed GPU cache must account for the bytes it actually owns.
if ! rg -q 'gpu_resident_used_bytes\(\)' crates/hanacreate-renderer/src/lib.rs || ! rg -q 'gpu_working_used_bytes\(\)' crates/hanacreate-renderer/src/lib.rs; then
  echo 'managed GPU allocation accounting is missing' >&2
  exit 1
fi

echo 'GPU memory policy verification passed'
