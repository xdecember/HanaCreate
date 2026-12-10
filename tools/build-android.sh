#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
sdk="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-"$HOME/Android/Sdk"}}"
gradle_args=()
restore_dir=""
patched_paths=()
backup_paths=()

restore_ndk_wrappers() {
  local index
  for ((index=${#patched_paths[@]}-1; index>=0; index--)); do
    cp -p "${backup_paths[index]}" "${patched_paths[index]}"
  done
  if [[ -n "$restore_dir" ]]; then
    rm -rf "$restore_dir"
  fi
}
trap restore_ndk_wrappers EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

case "$(uname -m)" in
  aarch64|arm64)
    # Maven's AAPT2 artifact is x86-64; prefer a working SDK wrapper (often QEMU-backed).
    if [[ -d "$sdk/build-tools" ]]; then
      aapt2_override=""
      while IFS= read -r candidate; do
        if [[ -x "$candidate" ]] && "$candidate" version >/dev/null 2>&1; then
          aapt2_override="$candidate"
        fi
      done < <(find "$sdk/build-tools" -mindepth 2 -maxdepth 2 -type f -name aapt2 -print | sort -V)
      if [[ -n "$aapt2_override" ]]; then
        gradle_args+=("-Pandroid.aapt2FromMavenOverride=$aapt2_override")
      fi
    fi

    # QEMU-backed NDK lld wrappers must preserve the symlink name (ld.lld / lld-link).
    # Otherwise lld.qemu-real sees argv[0]=lld.qemu-real and rejects itself as a generic driver.
    if [[ -d "$sdk/ndk" ]]; then
      while IFS= read -r linker_wrapper; do
        if grep -q '^exec qemu-x86_64 ' "$linker_wrapper" && ! grep -q 'qemu-x86_64 -0 ' "$linker_wrapper"; then
          if [[ -z "$restore_dir" ]]; then
            restore_dir="$(mktemp -d)"
          fi
          backup="$restore_dir/$(printf '%03d' "${#patched_paths[@]}").lld"
          cp -p "$linker_wrapper" "$backup"
          sed 's/^exec qemu-x86_64 /exec qemu-x86_64 -0 "$(basename "$0")" /' "$linker_wrapper" > "$restore_dir/patched"
          cat "$restore_dir/patched" > "$linker_wrapper"
          patched_paths+=("$linker_wrapper")
          backup_paths+=("$backup")
        fi
      done < <(find "$sdk/ndk" -path '*/toolchains/llvm/prebuilt/*/bin/lld' -type f -print)
    fi
    ;;
esac

if (($# == 0)); then
  set -- assembleDebug
fi
"$root/android/gradlew" -p "$root/android" "${gradle_args[@]}" "$@"
