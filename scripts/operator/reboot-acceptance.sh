#!/bin/bash
# SPDX-License-Identifier: MIT
#
# Operator-only live reboot acceptance test (live-acceptance.md runbook).
# OPERATOR ONLY: agents never run live mode; --help/--dry-run send nothing.
# The modem target comes from the one config file,
# $XDG_CONFIG_HOME/sagemcom/config.toml (else ~/.config/sagemcom/config.toml):
# create it with `sagemcom config init` and set modem.host, modem.user and
# modem.password. SAGEMCOM_HOST and SAGEMCOM_PORT override the target.

set -uo pipefail
SCRIPT_NAME="${BASH_SOURCE[0]##*/}"
BIN="${SAGEMCOM_BIN:-./target/release/sagemcom}"
HOST="${SAGEMCOM_HOST:-}"
PORT="${SAGEMCOM_PORT:-}"
readonly SCRIPT_NAME BIN
readonly PROBE='https://www.google.com/generate_204'
ENDPOINT=''
err() { printf 'ERROR: %s\n' "$*" >&2; }
usage() {
  printf 'Usage: %s --help | --dry-run | --i-am-the-operator\n\n' "$1"
  printf 'Operator-only live reboot test; --help/--dry-run send nothing.\n'
  printf 'Target: config.toml modem.host/modem.port (SAGEMCOM_HOST/PORT win).\n'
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
# Return the modem URL that the drop and reach polls use. A host that already
# names a port keeps it; a bare address gets the configured port.
endpoint() {
  local host="$1" port="$2"
  host="${host#http://}"
  host="${host#https://}"
  host="${host%/}"
  [[ -n "${port}" ]] || port=80
  if [[ "${host}" == *:* ]]; then
    printf 'http://%s' "${host}"
  else
    printf 'http://%s:%s' "${host}" "${port}"
  fi
}
# Resolve the poll target once: the environment wins, then config.toml. A
# missing or empty modem.host fails here, before any reboot.
resolve_target() {
  local value
  if [[ -z "${HOST}" ]]; then
    if ! value="$("$BIN" config get modem.host)"; then
      err 'cannot read config.toml; run: sagemcom config doctor'
      return 1
    fi
    HOST="${value}"
  fi
  if [[ -z "${PORT}" ]]; then
    if ! value="$("$BIN" config get modem.port)"; then
      err 'cannot read modem.port from config.toml'
      return 1
    fi
    PORT="${value}"
  fi
  if [[ -z "${HOST}" ]]; then
    err 'modem.host is empty; run: sagemcom config set modem.host <host>'
    return 1
  fi
  ENDPOINT="$(endpoint "${HOST}" "${PORT}")"
}
dry_run() {
  local url
  if [[ -n "${HOST}" ]]; then
    url="$(endpoint "${HOST}" "${PORT}")"
  else
    url='http://<config modem.host>:<config modem.port>'
  fi
  printf 'DRY RUN: nothing runs; no client is invoked.\n'
  printf 'pre:  %s --no-cache info -o json | jq %s\n' \
    "$BIN" "'{RebootCount,UpTime}'"
  printf '      %s --no-cache wan -o json | jq %s\n' "$BIN" "'.status'"
  printf 'reboot: %s system reboot --yes (once; never retried)\n' "$BIN"
  printf 'drop:  curl %s/ until it fails, up to 30 s\n' "${url}"
  printf 'reach: curl %s/ every 2 s, up to 120 s\n' "${url}"
  printf 'link:  %s --no-cache wan until .status == UP, every 5 s, up to 5 min\n' "$BIN"
  printf 'post: %s --no-cache info -o json ; %s --no-cache wan -o json\n' \
    "$BIN" "$BIN"
  printf 'probe: curl -fsS -o /dev/null -w %s %s\n' \
    "'%{http_code}'" "$PROBE"
}
pair() {
  jq -r '[(.RebootCount|numbers)//"",(.UpTime|numbers)//""]|@tsv' "$1"
}
# Read once the modem has settled; a WAN reply can lack its interface for a
# few seconds after the poll first sees UP. Retry a transient failure.
read_retry() {
  local label="$1" out="$2" i
  shift 2
  for i in {1..5}; do
    "$BIN" --no-cache "$@" > "$out" 2>"$out.err" && return 0
    (( i < 5 )) || { err "$label read failed: $(head -c 120 "$out.err")"; return 1; }
    sleep 3 || { err 'sleep failed'; return 1; }
  done
}
# Live: guard, pre-state, one reboot, reachability + WAN recovery, post-state, probe.
live() {
  local out pre post a b c d st code i t0 down reach wan_start
  guard "$1" || return 1
  for t in jq curl sleep; do
    command -v "$t" >/dev/null || { err "missing: $t"; return 1; }
  done
  resolve_target || return 1
  out="$(mktemp -d "${TMPDIR:-/tmp}/reboot-acc.XXXXXX")" ||
    { err 'mktemp failed'; return 1; }
  # --no-cache: a cached session is stale after the reboot, and a login that
  # still carries it is rejected (XMO_INVALID_SESSION_ERR).
  run "$BIN" --no-cache info -o json > "$out/pre-info" || return 1
  pre="$(pair "$out/pre-info")" || return 1
  IFS=$'\t' read -r a b <<< "$pre"
  run "$BIN" --no-cache wan -o json > "$out/pre-wan" || return 1
  printf 'pre: reboot_count=%s up_time=%s\n' "$a" "$b"
  t0="$(date +%s)"
  printf 'Reboot: %s system reboot --yes (once; no retry)\n' "$BIN"
  "$BIN" system reboot --yes ||
    err 'reboot non-zero; link drops by design; polling, no retry'

  # A reboot must actually drop the link. Wait for the first failure before
  # waiting for recovery; a modem that never drops did not reboot.
  down=0
  for i in {1..30}; do
    if ! curl -fsS -o /dev/null --max-time 2 "${ENDPOINT}/" 2>/dev/null; then
      down=$i
      break
    fi
    sleep 1 || { err 'sleep failed'; return 1; }
  done
  (( down > 0 )) ||
    { err 'modem never dropped; reboot not observed; record FAIL'; return 1; }
  printf 'modem dropped after %ss\n' "$(( $(date +%s) - t0 ))"

  # The modem is accessible again when its HTTP endpoint answers. Poll from
  # the drop; do not wait for a fixed delay.
  reach=0
  for i in {1..60}; do
    if curl -fsS -o /dev/null --max-time 2 "${ENDPOINT}/" 2>/dev/null; then
      reach=$i
      break
    fi
    sleep 2 || { err 'sleep failed'; return 1; }
  done
  (( reach > 0 )) ||
    { err 'modem did not answer HTTP within 120 s of the drop; record FAIL'; return 1; }
  printf 'modem reachable after %ss\n' "$(( $(date +%s) - t0 ))"

  # The reboot is a success only when the link is back: WAN status UP.
  wan_start="$(date +%s)"
  st=""
  for i in {1..60}; do
    st="$("$BIN" --no-cache wan -o json 2>/dev/null | jq -r '.status // empty')"
    [[ "$st" == "UP" ]] && break
    (( i < 60 )) ||
      { err "WAN did not come up (last status '${st}'); record FAIL"; return 1; }
    sleep 5 || { err 'sleep failed'; return 1; }
  done
  printf 'wan up after %ss\n' "$(( $(date +%s) - wan_start ))"

  read_retry 'post info' "$out/post-info" info -o json
  read_retry 'post wan' "$out/post-wan" wan -o json
  code="$(curl -fsS -o /dev/null -w '%{http_code}' "$PROBE")" ||
    { err 'internet probe failed'; return 1; }
  post="$(pair "$out/post-info")" || return 1
  IFS=$'\t' read -r c d <<< "$post"
  st="$(jq -r '.status // ""' "$out/post-wan")" ||
    { err 'cannot read WAN status'; return 1; }
  printf 'post: reboot_count=%s up_time=%s wan=%s probe=%s\n' \
    "$c" "$d" "$st" "$code"
  printf 'PASS: modem reachable, WAN up and probe ok.\n'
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
