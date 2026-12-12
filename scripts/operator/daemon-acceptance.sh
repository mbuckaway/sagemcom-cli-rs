#!/bin/bash
# SPDX-License-Identifier: MIT
#
# Operator-only daemon acceptance (live-acceptance.md §7): pre state, ONE
# reboot, recovery, post state, stop. The daemon runs its own cycle, which the
# operator observes in the daemon log; this script never triggers one.
# The daemon and this script read the one config file,
# $XDG_CONFIG_HOME/sagemcom/config.toml (else ~/.config/sagemcom/config.toml).
# --help/--dry-run invoke nothing.
set -uo pipefail
readonly SCRIPT_NAME="${BASH_SOURCE[0]##*/}"
readonly BIN="${SAGEMCOM_BIN:-./target/release/sagemcom}"
readonly POLL_TRIES=60 POLL_WAIT=5
err() { printf 'ERROR: %s\n' "$*" >&2; }
usage() {
  printf 'Usage: %s --help | --dry-run | --i-am-the-operator\n\n' "$1"
  printf '  The help and dry-run modes send nothing; only the live path\n'
  printf '  reboots, once.\n\n'
  printf 'Prepare the one config file (0600) before the live path:\n'
  printf '  sagemcom config init\n'
  printf '  sagemcom config set modem.host <host>\n'
  printf '  sagemcom config set modem.user <user>\n'
  printf '  sagemcom config set modem.password --stdin\n'
  printf 'Then install and start the daemon:\n'
  printf '  sagemcom-daemon install\n'
  printf '  sagemcom-daemon authorize   (macOS only)\n'
  printf '  sagemcom-daemon start\n'
}
# Refuse an agent context first, then CI, then a missing operator flag. Only
# the live path calls this, so --help/--dry-run stay readable for an agent.
guard() {
  [[ "${AGENT:-0}" == 1 ]] && { err 'refusing: AGENT=1'; return 1; }
  [[ "${CI:-0}" == 1 ]] && { err 'refusing: CI=1'; return 1; }
  [[ "$1" == true ]] || { err 'refusing: need --i-am-the-operator'; return 1; }
}
# Refuse when no daemon answers on the control socket that config.toml names.
# control.socket_path is empty for the platform default; never create, move or
# unlink the socket.
require_socket() {
  local p
  if ! p="$("$BIN" config get control.socket_path)"; then
    err 'cannot read config.toml; run: sagemcom config doctor'
    return 1
  fi
  if [[ -z "$p" && "$OSTYPE" == darwin* ]]; then
    p="${HOME}/Library/Application Support/sagemcom/daemon.sock"
  fi
  [[ -n "$p" ]] || p="${XDG_RUNTIME_DIR:+$XDG_RUNTIME_DIR/sagemcom-daemon.sock}"
  [[ -n "$p" ]] || p="${HOME}/.local/state/sagemcom/daemon.sock"
  if [[ ! -S "$p" ]]; then
    err "no control socket at '${p:-<unset>}' (RE12/RE13 incomplete)"
    return 1
  fi
}
# Print the exact operator sequence; invoke nothing.
dry_run() {
  printf 'DRY RUN: no command ran; no client invoked, no modem contact.\n'
  printf 'DRY RUN: the daemon reads config.toml; observe its log.\n'
  printf 'DRY RUN: %s daemon status\n' "$BIN"
  printf 'DRY RUN: %s wan -o json (pre-WAN)\n' "$BIN"
  printf 'DRY RUN: %s daemon reboot --yes (once; never retried)\n' "$BIN"
  printf 'DRY RUN: %s login every %s s, up to %s tries\n' \
    "$BIN" "$POLL_WAIT" "$POLL_TRIES"
  printf 'DRY RUN: %s wan -o json (post-WAN)\n' "$BIN"
  printf 'DRY RUN: %s daemon status (record the reboot count)\n' "$BIN"
  printf 'DRY RUN: %s daemon stop\n' "$BIN"
}
run() { "$@" || { err "failed: $*"; return 1; }; }
# Live: guard, socket, pre state, one reboot, poll, post, stop.
live() {
  local out i
  guard "$1" || return 1
  require_socket || return 1
  out="$(mktemp -d "${TMPDIR:-/tmp}/daemon-acc.XXXXXX")" ||
    { err 'mktemp failed'; return 1; }
  run "$BIN" daemon status > "$out/pre-status" || return 1
  run "$BIN" wan -o json > "$out/pre-wan" || return 1
  # A 409 is the cap or a busy cycle, not a retry: record it and poll.
  if "$BIN" daemon reboot --yes > "$out/reboot" 2>&1; then
    printf 'reboot: accepted (once; never retried)\n'
  else
    printf 'reboot: non-zero (409 cap/busy?); recorded, no retry\n'
  fi
  printf 'poll: %s login every %s s, up to %s tries\n' \
    "$BIN" "$POLL_WAIT" "$POLL_TRIES"
  for ((i = 1; i <= POLL_TRIES; i++)); do
    "$BIN" login >/dev/null 2>&1 && break
    ((i < POLL_TRIES)) || { err 'modem did not return'; return 1; }
    sleep "$POLL_WAIT" || { err 'sleep failed'; return 1; }
  done
  run "$BIN" wan -o json > "$out/post-wan" || return 1
  run "$BIN" daemon status > "$out/post-status" || return 1
  run "$BIN" daemon stop > "$out/stop" || return 1
  printf 'evidence: %s (pre/post status, WAN, reboot, stop)\n' "$out"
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
