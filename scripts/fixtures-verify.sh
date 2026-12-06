#!/bin/bash
#
# Verify fixtures against fixtures/python-sagemcom-api/manifest.json.
#
# Usage: fixtures-verify.sh [--root <dir>]
#
# The manifest is read from the repository fixtures directory. --root changes
# only the directory that holds the fixture files, so a test can run against a
# scratch copy. The script makes no network call.

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly SCRIPT_DIR
ROOT="${SCRIPT_DIR}/../fixtures/python-sagemcom-api"
readonly ROOT
readonly MANIFEST="${ROOT}/manifest.json"
NAMES=()
HASHES=()
SIZES=()

err() { echo "ERROR: $*" >&2; }

# Print the SHA-256 of one file; prefer sha256sum, fall back to shasum.
sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d' ' -f1
  else
    err "no SHA-256 tool: install sha256sum or shasum"
    return 1
  fi
}

# Read one-line JSON fixture entries into NAMES, HASHES and SIZES without jq.
read_manifest() {
  local line name sha bytes
  while IFS= read -r line; do
    [[ "$line" == *'"sha256"'* ]] || continue
    name="$(printf '%s\n' "$line" | sed -n 's/^[[:space:]]*"\([^"]*\)"[[:space:]]*:.*/\1/p')"
    sha="$(printf '%s\n' "$line" | sed -n 's/.*"sha256"[[:space:]]*:[[:space:]]*"\([0-9a-fA-F]*\)".*/\1/p')"
    bytes="$(printf '%s\n' "$line" | sed -n 's/.*"bytes"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p')"
    if [[ -z "$name" || -z "$sha" || -z "$bytes" ]]; then
      err "malformed manifest entry: $line"
      return 1
    fi
    NAMES+=("$name")
    HASHES+=("$sha")
    SIZES+=("$bytes")
  done < "$MANIFEST"
  if [[ ${#NAMES[@]} -eq 0 ]]; then
    err "manifest has no fixture entries: $MANIFEST"
    return 1
  fi
}

# Compare every fixture with the manifest and reject unlisted files.
verify() {
  local root="$1" failures=0 i name path actual size found
  if [[ ! -d "$root" ]]; then
    err "fixture root is not a directory: $root"
    return 1
  fi
  if [[ ! -f "$MANIFEST" ]]; then
    echo "BLOCKING: fixtures/python-sagemcom-api/manifest.json is missing" >&2
    return 1
  fi
  if ! grep -q '"schema"[[:space:]]*:[[:space:]]*1' "$MANIFEST"; then
    err "unsupported manifest schema (expected 1): $MANIFEST"
    return 1
  fi
  if ! read_manifest; then
    return 1
  fi
  for i in "${!NAMES[@]}"; do
    name="${NAMES[$i]}"
    path="${root}/${name}"
    if [[ ! -f "$path" ]]; then
      err "missing fixture: ${name}"
      failures=$((failures + 1))
      continue
    fi
    if ! actual="$(sha256_of "$path")"; then
      err "cannot hash fixture: ${name}"
      failures=$((failures + 1))
      continue
    fi
    if [[ "$actual" != "${HASHES[$i]}" ]]; then
      err "changed fixture: ${name} (sha256 ${actual}, manifest ${HASHES[$i]})"
      failures=$((failures + 1))
    fi
    size="$(wc -c < "$path" | tr -d '[:space:]')"
    if [[ "$size" != "${SIZES[$i]}" ]]; then
      err "changed fixture: ${name} (${size} bytes, manifest ${SIZES[$i]})"
      failures=$((failures + 1))
    fi
  done
  # manifest.json is metadata, not a fixture; skip it when a caller copies the
  # whole directory into the scratch root.
  for path in "$root"/*; do
    [[ -e "$path" ]] || continue
    name="$(basename "$path")"
    [[ "$name" == "manifest.json" ]] && continue
    if [[ ! -f "$path" ]]; then
      err "extra entry (not a regular file): ${name}"
      failures=$((failures + 1))
      continue
    fi
    found=0
    for i in "${!NAMES[@]}"; do
      if [[ "${NAMES[$i]}" == "$name" ]]; then
        found=1
        break
      fi
    done
    if [[ "$found" -eq 0 ]]; then
      err "extra fixture not in manifest: ${name}"
      failures=$((failures + 1))
    fi
  done
  if [[ "$failures" -ne 0 ]]; then
    err "verification failed: ${failures} problem(s)"
    return 1
  fi
  printf 'OK: %d fixtures verified against %s\n' "${#NAMES[@]}" "$MANIFEST"
}

# Parse arguments and run the verifier.
main() {
  local root="$ROOT"
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --root)
        if [[ $# -lt 2 ]]; then
          err "--root needs a directory"
          return 2
        fi
        root="$2"
        shift 2
        ;;
      --root=*) root="${1#*=}"; shift ;;
      -h|--help) echo "Usage: $(basename "$0") [--root <dir>]"; return 0 ;;
      *) err "unknown argument: $1"; return 2 ;;
    esac
  done
  verify "$root"
}

main "$@"
