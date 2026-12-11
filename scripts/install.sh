#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Linux installer for sagemcom: adds the GitHub Pages apt repository and
# installs the sagemcom deb (CLI + daemon). macOS uses Homebrew instead.

set -euo pipefail

BASE_URL='https://mbuckaway.github.io/sagemcom-cli-rs'
KEYRING='/usr/share/keyrings/sagemcom-archive-keyring.gpg'
SOURCES='/etc/apt/sources.list.d/sagemcom.sources'

usage() {
  printf 'Usage: %s [--help | --dry-run]\n' "${BASH_SOURCE[0]##*/}"
  printf 'Add the sagemcom apt repository and install the sagemcom package.\n'
  printf '  --help     print this help and exit\n'
  printf '  --dry-run  print the commands and change nothing\n'
}

dry_run=0
case "${1:-}" in
  '') ;;
  --help) usage; exit 0 ;;
  --dry-run) dry_run=1 ;;
  *) usage >&2; exit 2 ;;
esac

if [ "$(uname -s)" != 'Linux' ]; then
  printf 'This installer is Linux-only; on macOS use Homebrew (brew install --cask mbuckaway/sagemcom-cli-rs/sagemcom).\n'
  exit 0
fi

arch="$(dpkg --print-architecture)"
case "$arch" in
  amd64 | arm64 | armhf) ;;
  *)
    printf 'Unsupported architecture: %s (supported: amd64, arm64, armhf)\n' "$arch" >&2
    exit 1
    ;;
esac

sudo_cmd=()
if [ "$(id -u)" -ne 0 ]; then
  if ! command -v sudo >/dev/null 2>&1; then
    printf 'This installer needs root; run as root or install sudo.\n' >&2
    exit 1
  fi
  sudo_cmd=(sudo)
fi

# Print and, unless dry-run, execute one command.
run() {
  printf '+'
  printf ' %q' "$@"
  printf '\n'
  [ "$dry_run" -eq 1 ] && return 0
  "$@"
}

if [ "$dry_run" -eq 1 ]; then
  printf 'DRY RUN: nothing is installed.\n'
fi

run "${sudo_cmd[@]}" install -d -m 0755 /usr/share/keyrings /etc/apt/sources.list.d
run "${sudo_cmd[@]}" curl -fsSL \
  -o "$KEYRING" "$BASE_URL/sagemcom-archive-keyring.gpg"
run "${sudo_cmd[@]}" chmod 0644 "$KEYRING"

if [ "$dry_run" -eq 0 ]; then
  if ! [ -s "$KEYRING" ]; then
    printf 'The downloaded keyring is empty; refusing to continue.\n' >&2
    "${sudo_cmd[@]}" rm -f "$KEYRING"
    exit 1
  fi
fi

printf 'Writing %s\n' "$SOURCES"
if [ "$dry_run" -eq 0 ]; then
  printf 'Types: deb\nURIs: %s/\nSuites: stable\nComponents: main\nSigned-By: %s\n' \
    "$BASE_URL" "$KEYRING" | "${sudo_cmd[@]}" tee "$SOURCES" >/dev/null
else
  printf 'Types: deb\nURIs: %s/\nSuites: stable\nComponents: main\nSigned-By: %s\n' \
    "$BASE_URL" "$KEYRING"
fi

run "${sudo_cmd[@]}" apt-get update
run "${sudo_cmd[@]}" apt-get install -y sagemcom

printf 'sagemcom installed.\n'
