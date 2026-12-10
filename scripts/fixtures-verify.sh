#!/bin/bash
#
# Verify fixtures against their manifest: SHA-256, byte size, oracle flags,
# supplemental entries and docs/PINS.md pins. --root changes the fixture
# directory (supplemental paths resolve one level above it). --selftest proves
# the verifier catches drift using a mktemp -d copy. No network call is made.
# Usage: fixtures-verify.sh [--root <dir>] [--selftest]

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly SCRIPT_DIR
SCRIPT_NAME="$(basename "${BASH_SOURCE[0]}")"
readonly SCRIPT_NAME
ROOT="${SCRIPT_DIR}/../fixtures/python-sagemcom-api"
readonly ROOT
PINS_FILE="${SCRIPT_DIR}/../docs/PINS.md"
readonly PINS_FILE

NAMES=(); HASHES=(); SIZES=()
FAILURES=0; SELFTEST_TMP=""; SELFTEST_BIN=""; SELFTEST_FAILS=0

err() { echo "ERROR: $*" >&2; }
ok() { echo "ok: $*"; }
fail() { echo "FAIL: $*" >&2; }

# Remove the selftest scratch directory when the script exits.
cleanup_selftest() { [[ -z "${SELFTEST_TMP}" ]] || rm -rf "${SELFTEST_TMP}"; }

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

# Compare one manifest entry with its file, reporting a missing or changed file.
check_file() {
  local name="$1" path="$2" want_sha="$3" want_bytes="$4" actual size
  [[ -f "$path" ]] || { err "missing fixture: ${name}"; return 1; }
  actual="$(sha256_of "$path")" || { err "cannot hash fixture: ${name}"; return 1; }
  size="$(wc -c < "$path" | tr -d '[:space:]')"
  if [[ "$actual" != "$want_sha" || "$size" != "$want_bytes" ]]; then
    err "changed fixture: ${name} (sha256 ${actual}, ${size} bytes; manifest ${want_sha}, ${want_bytes})"
    return 1
  fi
  return 0
}

# Load one manifest category into NAMES/HASHES/SIZES and check each file.
# Arguments: fixture root, manifest path, jq filter (e.g. '.fixtures').
verify_category() {
  local root="$1" manifest="$2" filter="$3" rows name sha bytes oracle i
  rows="$(jq -r "${filter}"' | to_entries[]
    | [.key, (.value.sha256 // ""), ((.value.bytes // "") | tostring),
       (if (.value.oracle | type) == "boolean" then "y" else "n" end)]
    | @tsv' "$manifest")" \
    || { err "cannot read entries from manifest: ${manifest}"; return 1; }
  NAMES=(); HASHES=(); SIZES=()
  while IFS=$'\t' read -r name sha bytes oracle; do
    [[ -z "$name" ]] && continue
    [[ "$oracle" == "y" ]] || { err "entry missing oracle boolean: ${name}"; return 1; }
    NAMES+=("$name"); HASHES+=("$sha"); SIZES+=("$bytes")
  done <<< "$rows"
  for i in "${!NAMES[@]}"; do
    check_file "${NAMES[$i]}" "${root}/${NAMES[$i]}" \
      "${HASHES[$i]}" "${SIZES[$i]}" || FAILURES=$((FAILURES + 1))
  done
}

# Compare the manifest pins with the 40-hex SHAs and names in docs/PINS.md.
verify_pins() {
  local manifest="$1" line name sha expected="" actual
  [[ -f "$PINS_FILE" ]] || { err "pin file not found: ${PINS_FILE}"; return 1; }
  while IFS= read -r line; do
    [[ "$line" =~ ^\|[[:space:]]*([^|]+)[[:space:]]*\|.*\`([0-9a-f]{40})\` ]] || continue
    name="${BASH_REMATCH[1]}"
    sha="${BASH_REMATCH[2]}"
    name="${name%"${name##*[![:space:]]}"}"
    expected+="${name} ${sha}"$'\n'
  done < "$PINS_FILE"
  [[ -n "$expected" ]] || { err "no pins parsed from ${PINS_FILE}"; return 1; }
  actual="$(jq -r '.pin | to_entries[] | "\(.key) \(.value)"' "$manifest")" \
    || { err "cannot read pins from manifest: ${manifest}"; return 1; }
  [[ "$(printf '%s' "$expected" | sort)" == "$(printf '%s' "$actual" | sort)" ]] \
    || { err "manifest pin does not match ${PINS_FILE}"; return 1; }
}

# Verify fixtures, extra entries, supplemental files, oracle flags and pins.
verify() {
  local root="$1" manifest path name found i fixtures sup
  FAILURES=0
  [[ -d "$root" ]] || { err "fixture root is not a directory: ${root}"; return 1; }
  manifest="${root}/manifest.json"
  [[ -f "$manifest" ]] || { err "manifest not found: ${manifest}"; return 1; }
  jq -e . "$manifest" >/dev/null 2>&1 \
    || { err "manifest is not valid JSON: ${manifest}"; return 1; }
  jq -e '.schema == 1' "$manifest" >/dev/null 2>&1 \
    || { err "unsupported manifest schema (expected 1): ${manifest}"; return 1; }

  verify_category "$root" "$manifest" '.fixtures' || return 1
  fixtures=${#NAMES[@]}
  (( fixtures > 0 )) || { err "manifest has no fixture entries: ${manifest}"; return 1; }

  # No extra or non-regular entry may sit beside the fixtures; manifest.json is
  # metadata, not a fixture.
  for path in "$root"/*; do
    [[ -e "$path" ]] || continue
    name="$(basename "$path")"
    [[ "$name" == "manifest.json" ]] && continue
    if [[ ! -f "$path" ]]; then
      err "extra entry (not a regular file): ${name}"
      FAILURES=$((FAILURES + 1))
      continue
    fi
    found=0
    for i in "${!NAMES[@]}"; do
      [[ "${NAMES[$i]}" == "$name" ]] && { found=1; break; }
    done
    (( found == 1 )) || {
      err "extra fixture not in manifest: ${name}"; FAILURES=$((FAILURES + 1)); }
  done

  # Supplemental paths are relative to the fixture root; the two root fixtures
  # resolve to one level above it.
  verify_category "$root" "$manifest" '.supplemental // {}' || return 1
  sup=${#NAMES[@]}
  (( sup > 0 )) || { err "manifest has no supplemental entries: ${manifest}"; return 1; }

  verify_pins "$manifest" || FAILURES=$((FAILURES + 1))
  (( FAILURES == 0 )) || { err "verification failed: ${FAILURES} problem(s)"; return 1; }
  printf 'OK: %d fixtures, %d supplemental entries verified against %s\n' \
    "$fixtures" "$sup" "$manifest"
}

# Run the verifier on a scratch root and assert the expected exit class.
# Arguments: expected class (zero|nonzero), assertion label, fixture root.
expect() {
  local want="$1" label="$2" root="$3" rc good=0
  if bash "${SELFTEST_BIN}" --root "$root" >/dev/null 2>&1; then rc=0; else rc=$?; fi
  [[ "$want" == "zero" ]] && (( rc == 0 )) && good=1
  [[ "$want" == "nonzero" ]] && (( rc != 0 )) && good=1
  if (( good == 1 )); then
    ok "$label"
  else
    fail "$label (exit ${rc})"
    SELFTEST_FAILS=$((SELFTEST_FAILS + 1))
  fi
}

# Copy the fixtures to a scratch directory and prove the verifier catches drift.
selftest() {
  local src="$1" root manifest key keys fixture backup
  SELFTEST_TMP="$(mktemp -d)" || { err "mktemp failed"; return 1; }
  trap cleanup_selftest EXIT
  SELFTEST_BIN="${SCRIPT_DIR}/${SCRIPT_NAME}"
  root="${SELFTEST_TMP}/python-sagemcom-api"
  cp -R "${src%/}" "$root" || { err "cannot copy fixtures to ${root}"; return 1; }
  keys="$(jq -r '.supplemental | keys[]' "${src%/}/manifest.json")" \
    || { err "cannot read supplemental keys"; return 1; }
  while IFS= read -r key; do
    [[ -z "$key" ]] && continue
    cp "${src%/}/${key}" "${SELFTEST_TMP}/$(basename "$key")" \
      || { err "cannot copy supplemental fixture: ${key}"; return 1; }
  done <<< "$keys"

  expect zero "clean scratch copy verifies" "$root"
  manifest="${root}/manifest.json"
  fixture="${root}/$(jq -r '.fixtures | keys[0]' "$manifest")"
  backup="${SELFTEST_TMP}/fixture.orig"
  cp "$fixture" "$backup" || { err "cannot back up ${fixture}"; return 1; }
  printf 'X' >> "$fixture"
  expect nonzero "changed byte is detected" "$root"
  cp "$backup" "$fixture" || { err "cannot restore ${fixture}"; return 1; }

  : > "${root}/untracked.json" || { err "cannot add untracked file"; return 1; }
  expect nonzero "extra file is detected" "$root"
  rm -f "${root}/untracked.json" || { err "cannot remove untracked file"; return 1; }

  backup="${SELFTEST_TMP}/manifest.orig"
  cp "$manifest" "$backup" || { err "cannot back up manifest"; return 1; }
  jq '(.fixtures | keys[0]) as $k | del(.fixtures[$k].oracle)' "$backup" > "$manifest" \
    || { err "cannot strip oracle with jq"; return 1; }
  expect nonzero "missing oracle key is detected" "$root"
  cp "$backup" "$manifest" || { err "cannot restore manifest"; return 1; }

  (( SELFTEST_FAILS == 0 )) \
    || { err "selftest failed: ${SELFTEST_FAILS} assertion(s)"; return 1; }
}

# Parse arguments and run the verifier or its selftest.
main() {
  local root="$ROOT" mode="verify"
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --root)
        [[ $# -ge 2 ]] || { err "--root needs a directory"; return 2; }
        root="$2"; shift 2 ;;
      --root=*) root="${1#*=}"; shift ;;
      --selftest) mode="selftest"; shift ;;
      -h|--help) echo "Usage: ${SCRIPT_NAME} [--root <dir>] [--selftest]"; return 0 ;;
      *) err "unknown argument: $1"; return 2 ;;
    esac
  done
  command -v jq >/dev/null 2>&1 \
    || { err "jq is required by fixtures-verify.sh"; return 2; }
  if [[ "$mode" == "selftest" ]]; then
    selftest "$root"
  else
    verify "$root"
  fi
}

main "$@"
