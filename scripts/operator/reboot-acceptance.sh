#!/bin/bash
# SPDX-License-Identifier: MIT
#
# Operator-only live reboot acceptance test (live-acceptance.md runbook).
# OPERATOR ONLY: agents never run live mode; --help/--dry-run send nothing.

set -uo pipefail
SCRIPT_NAME="${BASH_SOURCE[0]##*/}"
BIN="${SAGEMCOM_BIN:-./target/release/sagemcom}"
readonly SCRIPT_NAME BIN
readonly PROBE='https://www.google.com/generate_204'
err() { printf 'ERROR: %s\n' "$*" >&2; }
usage() {
  printf 'Usage: %s --help | --dry-run | --i-am-the-operator\n\n' "$1"
  printf 'Operator-only live reboot test; --help/--dry-run send nothing.\n'
  printf 'Live reboots; agents must not run it; AGENT=1/CI=1 refused.\n'
}
# Refuse live unless the operator flag is present; AGENT/CI always refuse.
guard() {
  [[ "${AGENT:-0}" == 1 ]] && { err 'refusing: AGENT=1'; return 1; }
  [[ "${CI:-0}" == 1 ]] && { err 'refusing: CI=1'; return 1; }
  [[ "$1" == true ]] || { err 'refusing: need operator flag'; return 1; }
}
run() {
  if ! "$@"; then
    err "failed: $*"; return 1
  fi
}
dry_run() {
  printf 'DRY RUN: nothing runs; no client is invoked.\n'
  printf 'pre:  %s --no-cache info -o json | jq %s\n' \
    "$BIN" "'{RebootCount,UpTime}'"
  printf '      %s --no-cache wan -o json | jq %s\n' "$BIN" "'.status'"
  printf 'reboot: %s system reboot --yes (once; never retried)\n' "$BIN"
  printf 'wait: %s --no-cache info every 10 s, up to 30 tries (~5 min)\n' "$BIN"
  printf 'post: %s --no-cache info -o json ; %s --no-cache wan -o json\n' \
    "$BIN" "$BIN"
  printf 'probe: curl -fsS -o /dev/null -w %s %s\n' \
    "'%{http_code}'" "$PROBE"
}
pair() {
  jq -r '[(.RebootCount|numbers)//"",(.UpTime|numbers)//""]|@tsv' "$1"
}
# Live: guard, pre-state, one reboot, poll ~5 min, post-state, probe.
live() {
  local out pre post a b c d st code i
  guard "$1" || return 1
  for t in jq curl sleep; do
    command -v "$t" >/dev/null || { err "missing: $t"; return 1; }
  done
  out="$(mktemp -d "${TMPDIR:-/tmp}/reboot-acc.XXXXXX")" ||
    { err 'mktemp failed'; return 1; }
  # --no-cache: a cached session is stale after the reboot, and a login that
  # still carries it is rejected (XMO_INVALID_SESSION_ERR).
  run "$BIN" --no-cache info -o json > "$out/pre-info" || return 1
  pre="$(pair "$out/pre-info")" || return 1
  IFS=$'\t' read -r a b <<< "$pre"
  run "$BIN" --no-cache wan -o json > "$out/pre-wan" || return 1
  printf 'pre: reboot_count=%s up_time=%s\n' "$a" "$b"
  printf 'Reboot: %s system reboot --yes (once; no retry)\n' "$BIN"
  "$BIN" system reboot --yes ||
    err 'reboot non-zero; link drops by design; polling, no retry'
  printf 'Waiting up to ~5 min for the modem ...\n'
  for i in {1..30}; do
    "$BIN" --no-cache info >/dev/null 2>&1 && break
    (( i < 30 )) || { err 'modem did not return; record FAIL'; return 1; }
    sleep 10 || { err 'sleep failed'; return 1; }
  done
  run "$BIN" --no-cache info -o json > "$out/post-info" || return 1
  run "$BIN" --no-cache wan -o json > "$out/post-wan" || return 1
  code="$(curl -fsS -o /dev/null -w '%{http_code}' "$PROBE")" ||
    { err 'internet probe failed'; return 1; }
  post="$(pair "$out/post-info")" || return 1
  IFS=$'\t' read -r c d <<< "$post"
  st="$(jq -r '.status // ""' "$out/post-wan")" ||
    { err 'cannot read WAN status'; return 1; }
  printf 'post: reboot_count=%s up_time=%s wan=%s probe=%s\n' \
    "$c" "$d" "$st" "$code"
  printf 'Compare per runbook: count up/reset, WAN up, probe ok.\n'
  printf 'Evidence: %s\n' "$out"
}

main() {
  local mode=live op=false
  while (($#)); do
    case "$1" in
      -h|--help) usage "$SCRIPT_NAME"; return 0 ;;
      --dry-run) mode=dry ;;
      --i-am-the-operator) op=true ;;
      *) err "unknown option: $1"; return 2 ;;
    esac
    shift
  done
  if [[ "$mode" == dry ]]; then dry_run; return 0; fi
  live "$op"
}
main "$@"
