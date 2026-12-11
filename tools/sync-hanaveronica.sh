#!/usr/bin/env bash
# Copies HanaVeronica's format crates into vendor/hanaveronica so HanaCreate builds without
# reaching outside the repository. HanaVeronica stays the development home; this snapshot is
# generated and must not be edited in place.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DESTINATION="$ROOT/vendor/hanaveronica"
CRATES=(hv-identity hanacreate-format)
MODE=sync
SOURCE=

while [[ $# -gt 0 ]]; do
  case "$1" in
    --check) MODE=check; shift ;;
    --from)
      [[ $# -ge 2 ]] || { echo "error: --from needs a directory" >&2; exit 2; }
      SOURCE="$2"; shift 2 ;;
    *)
      echo "error: unknown argument $1" >&2
      exit 2 ;;
  esac
done

if [[ -z "$SOURCE" ]]; then
  SOURCE="${HANAVERONICA_ROOT:-$HOME/Projects/HanaVeronica}"
fi

digest_file() {
  sha256sum "$1" | cut -d' ' -f1
}

write_pin() {
  local commit="$1"
  {
    printf 'source repository: %s\n' "$(git -C "$SOURCE" remote get-url origin 2>/dev/null || echo unknown)"
    printf 'source commit: %s\n' "$commit"
    printf 'crates: %s\n' "${CRATES[*]}"
    printf '\n'
    while IFS= read -r file; do
      printf '%s  %s\n' "$(digest_file "$DESTINATION/$file")" "$file"
    done < <(cd "$DESTINATION" && pinned_files)
  } > "$DESTINATION/PIN.edited"
  mv "$DESTINATION/PIN.edited" "$DESTINATION/PIN"
}

pinned_files() {
  find . -type f \( -name '*.rs' -o -name 'Cargo.toml' -o -name 'LICENSE-*' \) | sed 's|^\./||' | sort
}

# The copied crates inherit the workspace license, so the vendored workspace manifest must carry
# the source workspace's license instead of a frozen placeholder. The license files travel with it.
sync_license() {
  local license
  license="$(awk '
    /^\[workspace.package\]/ { inside = 1; next }
    /^\[/ { inside = 0 }
    inside && /^license[[:space:]]*=/ {
      sub(/^license[[:space:]]*=[[:space:]]*/, "")
      gsub(/["[:space:]]/, "")
      print
      exit
    }
  ' "$SOURCE/Cargo.toml")"
  [[ -n "$license" ]] || { echo "error: $SOURCE/Cargo.toml has no workspace license" >&2; exit 1; }
  awk -v license="$license" '
    /^license[[:space:]]*=/ { print "license = \"" license "\""; next }
    { print }
  ' "$DESTINATION/Cargo.toml" > "$DESTINATION/Cargo.toml.edited"
  mv "$DESTINATION/Cargo.toml.edited" "$DESTINATION/Cargo.toml"
  local file
  for file in "$SOURCE"/LICENSE-* "$SOURCE"/NOTICE; do
    [[ -f "$file" ]] && cp "$file" "$DESTINATION/"
  done
  return 0
}

check_pin() {
  local recorded actual status=0
  [[ -f "$DESTINATION/PIN" ]] || { echo "error: vendor/hanaveronica/PIN is missing" >&2; exit 1; }
  while IFS= read -r line; do
    [[ "$line" == *"  "* ]] || continue
    recorded="${line%%  *}"
    actual="$(digest_file "$DESTINATION/${line#*  }" 2>/dev/null || echo missing)"
    if [[ "$recorded" != "$actual" ]]; then
      echo "drift: ${line#*  } (pinned $recorded, found $actual)" >&2
      status=1
    fi
  done < <(grep -E '^[0-9a-f]{64}  ' "$DESTINATION/PIN" || true)

  while IFS= read -r file; do
    if ! grep -qF "  $file" "$DESTINATION/PIN"; then
      echo "drift: $file is not in PIN" >&2
      status=1
    fi
  done < <(cd "$DESTINATION" && pinned_files)

  if [[ $status -eq 0 ]]; then
    echo "vendored HanaVeronica snapshot matches PIN ($(grep -c -E '^[0-9a-f]{64}  ' "$DESTINATION/PIN") files)"
  else
    echo "run tools/sync-hanaveronica.sh to refresh the snapshot from HanaVeronica" >&2
  fi
  return $status
}

if [[ "$MODE" == check ]]; then
  check_pin
  exit $?
fi

[[ -d "$SOURCE/.git" ]] || { echo "error: $SOURCE is not a HanaVeronica checkout (use --from)" >&2; exit 1; }
[[ -z "$(git -C "$SOURCE" status --porcelain)" ]] || {
  echo "error: $SOURCE has uncommitted changes; commit them there so PIN names a real revision" >&2
  exit 1
}

for crate in "${CRATES[@]}"; do
  [[ -d "$SOURCE/crates/$crate" ]] || { echo "error: $SOURCE/crates/$crate is missing" >&2; exit 1; }
  rm -rf "${DESTINATION:?}/crates/$crate"
  mkdir -p "$DESTINATION/crates"
  cp -r "$SOURCE/crates/$crate" "$DESTINATION/crates/$crate"
  rm -rf "$DESTINATION/crates/$crate/target"
done

sync_license
write_pin "$(git -C "$SOURCE" rev-parse HEAD)"
check_pin
