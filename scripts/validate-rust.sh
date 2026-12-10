#!/bin/bash
#
# Local gate for sagemcom-cli-rs: runs the step list in
# docs/CI-AND-RELEASE.md §11, reports "ok:"/"FAIL:" per step, and exits 1
# if any step failed. Resolves the repo root from this script's path, so
# it runs from any working directory.
#
# Usage: validate-rust.sh [--help]

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly SCRIPT_DIR
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
readonly REPO_ROOT
SCRIPT_NAME="$(basename "${BASH_SOURCE[0]}")"
readonly SCRIPT_NAME

readonly COVERAGE_IGNORE='src/main\.rs$'
readonly NIGHTLY='+nightly-2026-11-05'
readonly NO_SKIP_PATTERN='#\[[[:space:]]*ignore\b|autotests *= *false|required-features *='
readonly NO_REBOOT_PATTERN='operator_live_reboot|live_reboot'
readonly MIN_PERCENT=90

failures=0

#######################################
# Print an error message to stderr.
# Globals:
#   None
# Arguments:
#   Error message
# Outputs:
#   Writes to stderr
#######################################
err() {
  echo "[$(date +'%Y-%m-%dT%H:%M:%S%z')]: ERROR: $*" >&2
}

usage() {
  cat <<EOF
Usage: ${SCRIPT_NAME} [--help]

Run the full local gate (docs/CI-AND-RELEASE.md §11) from the repo root.
Every step runs even after a failure; the exit status is 1 if any failed.

Steps, in order: gitleaks, cargo fmt, cargo clippy, cargo doc (deny
warnings), doctests, nextest list asserts (unit, functional), nextest
runs (unit, functional), llvm-cov clean + unit/functional coverage,
llvm-cov report and the >= ${MIN_PERCENT}% lines/branches assert, cargo
deny, cargo audit, cargo machete, cargo hack --rust-version,
scripts/fixtures-verify.sh, scripts/parity-tests-verify.sh --check, the
fail-closed no-skip grep over crates/, and the fail-closed live-reboot
grep over crates/.

Options:
  -h, --help     Show this help message
EOF
}

#######################################
# Run one gate step and record its result.
# Globals:
#   failures
# Arguments:
#   Step label, then the command word and its arguments
# Returns:
#   0 always; increments failures when the step fails
#######################################
run() {
  local label="$1"
  shift

  if "$@"; then
    printf 'ok: %s\n' "${label}"
  else
    printf 'FAIL: %s\n' "${label}" >&2
    failures=$((failures + 1))
  fi
}

#######################################
# Assert a nextest profile selects at least one test.
# Arguments:
#   Profile name
# Returns:
#   0 if at least one test is selected, non-zero otherwise
#######################################
assert_tests_selected() {
  local profile="$1"
  cargo nextest list -P "${profile}" --locked --message-format json \
    | jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0'
}

#######################################
# Build docs with rustdoc warnings promoted to errors.
# Arguments:
#   None
# Returns:
#   0 on success, non-zero on error
#######################################
doc_warnings() {
  RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
}

#######################################
# Print coverage percentages and enforce the floors.
# Globals:
#   MIN_PERCENT
# Arguments:
#   None
# Outputs:
#   Writes "coverage: ..." to stdout
# Returns:
#   0 if line and branch coverage meet the floor, non-zero otherwise
#######################################
coverage_thresholds() {
  jq -er --argjson floor "${MIN_PERCENT}" '
    .data[0].totals as $t
    | "coverage: lines \($t.lines.percent)%, branches \($t.branches.percent)%",
      ($t.lines.percent >= $floor and $t.branches.percent >= $floor
       and $t.branches.count > 0)
  ' target/llvm-cov.json
}

#######################################
# Fail-closed no-skip check: a match fails the step, grep status 1 (no
# match) passes, and any other status (bad pattern, unreadable tree)
# also fails.
# Globals:
#   NO_SKIP_PATTERN
# Arguments:
#   None
# Returns:
#   0 when nothing matched, 1 otherwise
#######################################
no_skipped_tests() {
  local status
  grep -RIn --exclude-dir=target -E "${NO_SKIP_PATTERN}" crates/
  status=$?
  if (( status == 1 )); then
    return 0
  fi
  if (( status == 0 )); then
    err "skip marker found under crates/; a test must not be skipped"
  else
    err "no-skip grep failed with status ${status}"
  fi
  return 1
}

#######################################
# Fail-closed live-reboot check, mirroring the gate's lint job: a match
# fails the step, grep status 1 (no match) passes, and any other status
# (bad pattern, unreadable tree) also fails.
# Globals:
#   NO_REBOOT_PATTERN
# Arguments:
#   None
# Returns:
#   0 when nothing matched, 1 otherwise
#######################################
no_live_reboot() {
  local status
  grep -RIn --exclude-dir=target -E "${NO_REBOOT_PATTERN}" crates/
  status=$?
  if (( status == 1 )); then
    return 0
  fi
  if (( status == 0 )); then
    err "live-reboot identifier found under crates/; PARITY.md §8 item 10 forbids it"
  else
    err "live-reboot grep failed with status ${status}"
  fi
  return 1
}

main() {
  local arg

  for arg in "$@"; do
    case "${arg}" in
      -h|--help)
        usage
        return 0
        ;;
      *)
        err "unknown argument: ${arg}"
        usage >&2
        return 2
        ;;
    esac
  done

  if ! cd "${REPO_ROOT}"; then
    err "cannot enter repository root: ${REPO_ROOT}"
    return 1
  fi

  run 'gitleaks git' \
    gitleaks git --config .gitleaks.toml --redact --no-banner \
    --log-opts="--all"
  run 'cargo fmt' cargo fmt --all --check
  run 'cargo clippy' \
    cargo clippy --workspace --all-targets --locked --keep-going \
    -- -D warnings
  run 'cargo doc (RUSTDOCFLAGS=-D warnings)' doc_warnings
  run 'cargo test --doc' cargo test --doc --workspace --locked
  run 'nextest list -P unit' assert_tests_selected unit
  run 'nextest list -P functional' assert_tests_selected functional
  run 'nextest run -P unit' \
    cargo nextest run -P unit --locked --no-fail-fast
  run 'nextest run -P functional' \
    cargo nextest run -P functional --locked --no-fail-fast

  run 'llvm-cov clean' cargo "${NIGHTLY}" llvm-cov clean --workspace
  run 'llvm-cov -P unit (no report)' \
    cargo "${NIGHTLY}" llvm-cov nextest --no-report -P unit --locked \
    --branch --ignore-filename-regex "${COVERAGE_IGNORE}"
  run 'llvm-cov -P functional (no report)' \
    cargo "${NIGHTLY}" llvm-cov nextest --no-report -P functional --locked \
    --branch --ignore-filename-regex "${COVERAGE_IGNORE}"
  run 'llvm-cov report' \
    cargo "${NIGHTLY}" llvm-cov report --branch --json \
    --ignore-filename-regex "${COVERAGE_IGNORE}" \
    --output-path target/llvm-cov.json
  run "coverage >= ${MIN_PERCENT}% lines and branches" coverage_thresholds

  run 'cargo deny' cargo deny --locked --config deny.toml check
  run 'cargo audit' cargo audit
  run 'cargo machete' cargo machete
  run 'cargo hack --rust-version' \
    cargo hack check --rust-version --workspace --all-targets --locked

  run 'fixtures-verify' bash scripts/fixtures-verify.sh
  run 'parity-tests-verify --check' \
    bash scripts/parity-tests-verify.sh --check
  run 'no skipped tests under crates/' no_skipped_tests
  run 'no live reboot under crates/' no_live_reboot

  if (( failures > 0 )); then
    err "${failures} gate step(s) failed"
    return 1
  fi

  echo 'all gate steps passed'
  return 0
}

main "$@"
