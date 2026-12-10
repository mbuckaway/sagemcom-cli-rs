#!/bin/bash
#
# Guard a release tag before it is pushed: the tag is semver, it matches the
# root [workspace.package] version, no member crate declares its own version,
# and the tagged commit is an ancestor of the remote main ref. The Gate
# success check-run and LIVE_ACCEPTANCE_SHA checks need the live repository
# and stay in release.yml.
# Run from the repository root.
# Usage: release-guard.sh --tag <tag> --commit <sha> [--root-manifest <path>]
#        [--remote <ref>] [--selftest]

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly SCRIPT_DIR
SCRIPT_NAME="$(basename "${BASH_SOURCE[0]}")"
readonly SCRIPT_NAME

TAG=""
SELFTEST_TMP=""
SELFTEST_BIN=""
SELFTEST_FAILS=0

err() { echo "ERROR: $*" >&2; }
ok() { echo "ok: $*"; }
fail() { echo "FAIL: $*" >&2; }
blocking() { echo "BLOCKING: $*" >&2; }

# Remove the selftest scratch directory when the script exits.
cleanup_selftest() {
  [[ -z "${SELFTEST_TMP}" ]] || rm -rf -- "${SELFTEST_TMP}"
}

# Read [workspace.package] version from a root manifest; print nothing if the
# section or key is absent. Arguments: manifest path. Outputs: version line.
root_version_of() {
  awk '
    /^[[:space:]]*\[/ {
      in_pkg = ($0 ~ /^[[:space:]]*\[workspace\.package\]/)
      next
    }
    in_pkg && /^[[:space:]]*version[[:space:]]*=/ {
      line = $0
      sub(/^[^=]*=[[:space:]]*/, "", line)
      sub(/[[:space:]]*(#.*)?$/, "", line)
      gsub(/["\047]/, "", line)
      print line
      exit
    }
  ' "$1"
}

# Check 1: strip one leading v, then require X.Y.Z or X.Y.Z-pre.
check_semver() {
  local raw="$1"
  local normalized
  normalized="${raw#v}"
  if [[ ! "${normalized}" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]
  then
    blocking "tag '${raw}' is not semver (expected X.Y.Z or X.Y.Z-pre)"
    return 1
  fi
  TAG="${normalized}"
  ok "tag ${TAG} is semver"
}

# Check 2: the root [workspace.package] version equals the normalized tag.
# Arguments: manifest path, expected version.
check_root_version() {
  local manifest="$1"
  local want="$2"
  local version
  if [[ ! -f "${manifest}" ]]; then
    blocking "root manifest not found: ${manifest}"
    return 1
  fi
  if ! version="$(root_version_of "${manifest}")"; then
    blocking "cannot read [workspace.package] version from ${manifest}"
    return 1
  fi
  if [[ -z "${version}" ]]; then
    blocking "no [workspace.package] version in ${manifest}"
    return 1
  fi
  if [[ "${version}" != "${want}" ]]; then
    blocking "root version '${version}' does not equal tag '${want}'"
    return 1
  fi
  ok "root version ${version} matches tag ${want}"
}

# Check 3: no crates/*/Cargo.toml may declare a literal `version =` line;
# members must inherit with `version.workspace = true`.
check_member_versions() {
  local file line n
  set -- crates/*/Cargo.toml
  if [ ! -e "$1" ]; then
    err 'no member manifests found under crates/'
    return 1
  fi
  for file in "$@"; do
    [[ -e "${file}" ]] || continue
    n=0
    while IFS= read -r line || [[ -n "${line}" ]]; do
      n=$((n + 1))
      [[ "${line}" =~ ^[[:space:]]*version[[:space:]]*= ]] || continue
      blocking "member ${file} line ${n} declares a literal version: ${line}"
      return 1
    done < "${file}"
  done
  ok "no member crate declares its own version"
}

# Check 4: the commit is an ancestor of the remote main ref. The ref must
# already exist locally (fetch origin main first); this guard never fetches.
# Arguments: commit, remote ref.
check_ancestor() {
  local commit="$1"
  local remote="$2"
  if ! git rev-parse --git-dir >/dev/null 2>&1; then
    blocking "not inside a git repository"
    return 1
  fi
  if ! git rev-parse --verify --quiet "${commit}^{commit}" >/dev/null
  then
    blocking "commit not found: ${commit}"
    return 1
  fi
  if ! git rev-parse --verify --quiet "${remote}^{commit}" >/dev/null
  then
    blocking "remote ref not found: ${remote} (fetch origin main first)"
    return 1
  fi
  if ! git merge-base --is-ancestor "${commit}" "${remote}"; then
    blocking "commit ${commit} is not an ancestor of ${remote}"
    return 1
  fi
  ok "commit ${commit} is an ancestor of ${remote}"
}

# Run the guard in a scratch repo and assert its exit class, and that its
# output contains a needle when one is given. Arguments: expected class
# (zero|nonzero), label, repo directory, output needle ("" for none), then
# guard arguments.
expect() {
  local want="$1"
  local label="$2"
  local repo="$3"
  local needle="$4"
  local rc=0
  local out
  local good=0
  local why
  shift 4
  out="${SELFTEST_TMP}/expect.out"
  if ( cd "${repo}" && bash "${SELFTEST_BIN}" "$@" ) >"${out}" 2>&1; then
    rc=0
  else
    rc=$?
  fi
  if [[ "${want}" == "zero" ]] && (( rc == 0 )); then
    good=1
  fi
  if [[ "${want}" == "nonzero" ]] && (( rc != 0 )); then
    good=1
  fi
  if (( good == 1 )) \
    && { [[ -z "${needle}" ]] || grep -qF -- "${needle}" "${out}"; }
  then
    ok "selftest: ${label}"
  else
    why="exit ${rc}, expected ${want}"
    [[ -z "${needle}" ]] || why="${why}, output without '${needle}'"
    fail "selftest: ${label} (${why})"
    sed 's/^/    /' "${out}" >&2
    SELFTEST_FAILS=$((SELFTEST_FAILS + 1))
  fi
}

# Build a scratch git repo and prove the guard accepts a valid release and
# rejects bad semver, a version mismatch, a member literal version, and a
# commit that is not an ancestor of origin/main.
selftest() {
  local repo main_sha topic_sha
  SELFTEST_TMP="$(mktemp -d)" || { err "mktemp failed"; return 1; }
  trap cleanup_selftest EXIT
  SELFTEST_BIN="${SCRIPT_DIR}/${SCRIPT_NAME}"
  repo="${SELFTEST_TMP}/repo"
  mkdir -p "${repo}/crates/demo" \
    || { err "cannot create scratch repo"; return 1; }
  if ! git -C "${repo}" init -q; then
    err "selftest: git init failed"
    return 1
  fi
  git -C "${repo}" config user.email "release-guard@example.invalid" \
    || { err "selftest: cannot set git email"; return 1; }
  git -C "${repo}" config user.name "release guard selftest" \
    || { err "selftest: cannot set git name"; return 1; }
  git -C "${repo}" checkout -q -b main \
    || { err "selftest: cannot create main"; return 1; }

  printf '%s\n' \
    '[workspace]' \
    'members = ["crates/demo"]' \
    '' \
    '[workspace.package]' \
    'version = "0.1.0"' \
    > "${repo}/Cargo.toml" \
    || { err "selftest: cannot write root manifest"; return 1; }
  printf '%s\n' \
    '[package]' \
    'name = "demo"' \
    'version.workspace = true' \
    > "${repo}/crates/demo/Cargo.toml" \
    || { err "selftest: cannot write member manifest"; return 1; }

  git -C "${repo}" add Cargo.toml crates/demo/Cargo.toml \
    || { err "selftest: cannot stage files"; return 1; }
  git -C "${repo}" commit -q -m "selftest: initial" \
    || { err "selftest: cannot commit"; return 1; }
  main_sha="$(git -C "${repo}" rev-parse HEAD)" \
    || { err "selftest: cannot resolve main"; return 1; }
  git -C "${repo}" update-ref refs/remotes/origin/main "${main_sha}" \
    || { err "selftest: cannot create origin/main"; return 1; }

  git -C "${repo}" checkout -q -b topic \
    || { err "selftest: cannot create topic"; return 1; }
  printf 'local only\n' > "${repo}/local.txt" \
    || { err "selftest: cannot write topic file"; return 1; }
  git -C "${repo}" add local.txt \
    || { err "selftest: cannot stage topic file"; return 1; }
  git -C "${repo}" commit -q -m "selftest: local only" \
    || { err "selftest: cannot commit topic"; return 1; }
  topic_sha="$(git -C "${repo}" rev-parse HEAD)" \
    || { err "selftest: cannot resolve topic"; return 1; }

  expect zero "passing case accepted" \
    "${repo}" "" --tag 0.1.0 --commit "${main_sha}"
  expect nonzero "bad semver rejected" \
    "${repo}" "is not semver" --tag 0.1 --commit "${main_sha}"
  expect nonzero "version mismatch rejected" \
    "${repo}" "" --tag 0.1.1 --commit "${main_sha}"

  printf 'version = "0.1.0"\n' >> "${repo}/crates/demo/Cargo.toml" \
    || { err "selftest: cannot add literal version"; return 1; }
  expect nonzero "member literal version rejected" \
    "${repo}" "" --tag 0.1.0 --commit "${main_sha}"
  git -C "${repo}" checkout -q -- crates/demo/Cargo.toml \
    || { err "selftest: cannot restore member manifest"; return 1; }

  expect nonzero "non-ancestor commit rejected" \
    "${repo}" "" --tag 0.1.0 --commit "${topic_sha}"

  if (( SELFTEST_FAILS != 0 )); then
    err "selftest failed: ${SELFTEST_FAILS} case(s)"
    return 1
  fi
  ok "selftest: all cases behaved as expected"
}

usage() {
  cat <<EOF
Usage: ${SCRIPT_NAME} --tag <tag> --commit <sha> [--root-manifest <path>]
       [--remote <ref>] [--selftest]

Check a release tag against the root workspace version and remote main.
Run from the repository root.

Options:
  --tag <tag>            Version, with or without a leading v
  --commit <sha>         Commit the tag points at
  --root-manifest <path> Root Cargo.toml (default: Cargo.toml)
  --remote <ref>         Remote main ref (default: origin/main)
  --selftest             Build a scratch repo and test the guard
EOF
}

# Parse arguments, then run either the selftest or the four checks in order.
main() {
  local tag=""
  local commit=""
  local root_manifest="Cargo.toml"
  local remote="origin/main"
  local mode="check"

  while [[ $# -gt 0 ]]; do
    case "$1" in
      --tag)
        [[ $# -ge 2 ]] || { err "--tag needs a value"; usage >&2; return 2; }
        tag="$2"; shift 2 ;;
      --tag=*) tag="${1#*=}"; shift ;;
      --commit)
        [[ $# -ge 2 ]] || { err "--commit needs a value"; usage >&2; return 2; }
        commit="$2"; shift 2 ;;
      --commit=*) commit="${1#*=}"; shift ;;
      --root-manifest)
        [[ $# -ge 2 ]] \
          || { err "--root-manifest needs a path"; usage >&2; return 2; }
        root_manifest="$2"; shift 2 ;;
      --root-manifest=*) root_manifest="${1#*=}"; shift ;;
      --remote)
        [[ $# -ge 2 ]] || { err "--remote needs a ref"; usage >&2; return 2; }
        remote="$2"; shift 2 ;;
      --remote=*) remote="${1#*=}"; shift ;;
      --selftest) mode="selftest"; shift ;;
      -h|--help) usage; return 0 ;;
      *) err "unknown argument: $1"; usage >&2; return 2 ;;
    esac
  done

  if [[ "${mode}" == "selftest" ]]; then
    selftest || return 1
    return 0
  fi

  [[ -n "${tag}" ]] || { err "--tag is required"; usage >&2; return 2; }
  [[ -n "${commit}" ]] \
    || { err "--commit is required"; usage >&2; return 2; }

  check_semver "${tag}" || return 1
  check_root_version "${root_manifest}" "${TAG}" || return 1
  check_member_versions || return 1
  check_ancestor "${commit}" "${remote}" || return 1
  return 0
}

main "$@"
