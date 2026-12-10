#!/bin/bash
#
# Verify that every `match`/`fixed` row in docs/PARITY.md names a test that
# exists in the nextest profile the row declares. Optionally write the
# generated docs/PARITY-LEDGER.md.
#
# Usage: parity-tests-verify.sh [--check|--write|--selftest] [options]
#
# Row grammar (the `rust_tests` cell of a table that has both a `rust_tests`
# and a `status` column):
#   * entries are separated by `;`
#   * an entry is `-P <cat>: <name>`, where <cat> is one of
#     unit|functional|integration|smoke; <name> must be a testcase in
#     `cargo nextest list -P <cat> --locked --message-format json`
#   * a bare backticked entry (the Kani cell) must resolve as `fn <name>`
#   * any other text in a `match`/`fixed` row is an error
#   * `unverified` rows may carry prose and are counted, not enforced
#
# Test names resolve by exact match first; a declared name containing `::` must
# be a suffix of an actual name (`::<declared>`), and a bare declared name may
# also match as `::<declared>`. More than one suffix candidate is an error.
# Profile lists are produced once per run and cached in a temporary directory.
#
# --write refuses a dirty docs/PARITY.md and parses HEAD only. The ledger's PR
# column is the newest commit that touched the row's line (`git log -L -n 1`);
# it prints #N when that subject contains "(#N)", otherwise `local`, and never
# skips to an older PR. The ledger is generated and must not be hand-edited.
#
# Target: Bash 3.2 (stock macOS). No set -e: every command is checked.

set -uo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd) || {
  echo "ERROR: cannot resolve script directory" >&2
  exit 1
}
readonly SCRIPT_DIR
SCRIPT_NAME=$(basename "${BASH_SOURCE[0]}") || {
  echo "ERROR: cannot resolve script name" >&2
  exit 1
}
readonly SCRIPT_NAME
readonly SCRIPT_PATH="${SCRIPT_DIR}/${SCRIPT_NAME}"

readonly DOC_REL="docs/PARITY.md"
readonly LEDGER_REL="docs/PARITY-LEDGER.md"
readonly ALLOWED_PROFILES="unit functional integration smoke"

MODE="check"
FILE_OVERRIDE=""
LIST_DIR=""
CRATES_DIR=""
REPO_ROOT=""
WORK_DIR=""
PROFILE_NAMES_DIR=""
DOC_SOURCE_LABEL=""
ERROR_COUNT=0
TOTAL_ROWS=0
MATCH_FIXED=0
UNVERIFIED=0
LEDGER_SECTION=()
LEDGER_ROW=()
LEDGER_CONTRACT=()
LEDGER_STATUS=()
LEDGER_TESTS=()
LEDGER_PROFILE=()
LEDGER_LINE=()

err() {
  echo "[$(date +'%Y-%m-%dT%H:%M:%S%z')]: ERROR: $*" >&2
}

warn() {
  echo "[$(date +'%Y-%m-%dT%H:%M:%S%z')]: NOTE: $*" >&2
}

die() {
  err "$*"
  exit 1
}

usage() {
  cat <<EOF
Usage: ${SCRIPT_NAME} [--check|--write|--selftest] [options]

  --check       Verify parity rows (default).
  --write       Verify, then write ${LEDGER_REL}.
  --selftest    Run the fixture self-test.
  --file PATH   Check PATH instead of the committed ${DOC_REL}.
  --list-dir D  Read nextest JSON from D/<profile>.json (test use).
  --crates-dir D  Search D for Kani functions (default: <root>/crates).
  -h, --help    Show this help.

Exit: 0 clean, 1 row/environment error, 2 usage error.
EOF
}

usage_error() {
  err "$*"
  usage >&2
  exit 2
}

# Trim leading and trailing whitespace from a cell.
trim_cell() {
  local value="$1"
  value="${value#"${value%%[![:space:]]*}"}"
  value="${value%"${value##*[![:space:]]}"}"
  printf '%s' "${value}"
}

ensure_work_dir() {
  if [[ -n "${WORK_DIR}" ]]; then
    return 0
  fi
  if ! WORK_DIR=$(mktemp -d "${TMPDIR:-/tmp}/parity-tests-verify.XXXXXX"); then
    die "cannot create a temporary directory"
  fi
  trap 'rm -rf "${WORK_DIR}"' EXIT
}

detect_repo() {
  if ! REPO_ROOT=$(git rev-parse --show-toplevel 2>/dev/null); then
    REPO_ROOT=""
  fi
}

# Copy the document to check into $WORK_DIR/input.md.
load_doc() {
  ensure_work_dir
  local input="${WORK_DIR}/input.md"
  local work_doc="${REPO_ROOT}/${DOC_REL}"

  # --write always parses the committed document: ledger line numbers must
  # describe HEAD, never a mixed working-tree copy.
  if [[ "${MODE}" == "write" ]]; then
    if [[ -z "${REPO_ROOT}" ]]; then
      die "--write requires a git repository"
    fi
    if ! git -C "${REPO_ROOT}" cat-file -e "HEAD:${DOC_REL}" 2>/dev/null; then
      die "cannot read HEAD:${DOC_REL}; commit ${DOC_REL} before --write"
    fi
    if ! git -C "${REPO_ROOT}" show "HEAD:${DOC_REL}" > "${input}"; then
      die "cannot read HEAD:${DOC_REL}"
    fi
    DOC_SOURCE_LABEL="HEAD:${DOC_REL}"
    return 0
  fi

  if [[ -n "${FILE_OVERRIDE}" ]]; then
    if [[ ! -f "${FILE_OVERRIDE}" ]]; then
      die "file not found: ${FILE_OVERRIDE}"
    fi
    if ! cp "${FILE_OVERRIDE}" "${input}"; then
      die "cannot read ${FILE_OVERRIDE}"
    fi
    DOC_SOURCE_LABEL="${FILE_OVERRIDE}"
    return 0
  fi

  if [[ -n "${REPO_ROOT}" ]]; then
    local dirty
    dirty=$(git -C "${REPO_ROOT}" status --porcelain -- "${DOC_REL}" 2>/dev/null) || dirty=""
    if [[ -n "${dirty}" && -f "${work_doc}" ]]; then
      if ! cp "${work_doc}" "${input}"; then
        die "cannot read ${work_doc}"
      fi
      DOC_SOURCE_LABEL="${DOC_REL} (working tree)"
      warn "${DOC_REL} has uncommitted changes; checking the working tree"
      return 0
    fi
    if git -C "${REPO_ROOT}" cat-file -e "HEAD:${DOC_REL}" 2>/dev/null; then
      if ! git -C "${REPO_ROOT}" show "HEAD:${DOC_REL}" > "${input}"; then
        die "cannot read HEAD:${DOC_REL}"
      fi
      DOC_SOURCE_LABEL="HEAD:${DOC_REL}"
      return 0
    fi
  fi

  work_doc="${SCRIPT_DIR}/../${DOC_REL}"
  if [[ ! -f "${work_doc}" ]]; then
    die "parity document not found: ${DOC_REL}"
  fi
  if ! cp "${work_doc}" "${input}"; then
    die "cannot read ${work_doc}"
  fi
  DOC_SOURCE_LABEL="${work_doc}"
}

# Produce the sorted testcase-name list for one profile, once per run.
ensure_profile() {
  local cat="$1"
  local names="${PROFILE_NAMES_DIR}/${cat}.names"
  local json="${PROFILE_NAMES_DIR}/${cat}.json"

  if [[ -f "${names}" ]]; then
    return 0
  fi
  if [[ -n "${LIST_DIR}" ]]; then
    if [[ ! -f "${LIST_DIR}/${cat}.json" ]]; then
      err "no test list for profile '${cat}' in ${LIST_DIR}"
      return 1
    fi
    if ! cp "${LIST_DIR}/${cat}.json" "${json}"; then
      err "cannot read ${LIST_DIR}/${cat}.json"
      return 1
    fi
  else
    local errlog="${PROFILE_NAMES_DIR}/${cat}.err"
    if [[ -z "${REPO_ROOT}" ]]; then
      err "not inside a git repository; pass --list-dir"
      return 1
    fi
    if ! ( cd "${REPO_ROOT}" && \
      cargo nextest list -P "${cat}" --locked --message-format json ) \
      > "${json}" 2> "${errlog}"; then
      err "cargo nextest list -P ${cat} failed: $(tr '\n' ' ' < "${errlog}")"
      return 1
    fi
  fi

  if ! jq -r '."rust-suites" | to_entries[] | ((.value.testcases) // {}) | keys[]' \
    "${json}" | LC_ALL=C sort -u > "${names}"; then
    err "cannot parse nextest JSON for profile '${cat}'"
    return 1
  fi
  if [[ ! -s "${names}" ]]; then
    err "profile '${cat}' lists no tests"
    return 1
  fi
}

# Resolve a declared test name in its profile.
#
# Exact name first. Otherwise the declared name must be a `::`-suffix of an
# actual name (`::<declared>`); a bare declared name may match that way too.
# Exactly one suffix candidate resolves; more than one is ambiguous (return 2),
# and none is a miss (return 1).
resolve_test() {
  local cat="$1"
  local name="$2"
  local names="${PROFILE_NAMES_DIR}/${cat}.names"
  local suffix count

  if grep -Fqx -- "${name}" "${names}"; then
    return 0
  fi

  suffix="::${name}"
  count=$(awk -v s="${suffix}" '
    length($0) > length(s) && substr($0, length($0) - length(s) + 1) == s { n++ }
    END { print n + 0 }
  ' "${names}")
  if [[ "${count}" == "1" ]]; then
    return 0
  fi
  if [[ "${count}" -gt 1 ]]; then
    return 2
  fi
  return 1
}

# Resolve a bare backticked token as a Rust `fn`.
resolve_kani() {
  local name="$1"
  local dir="${CRATES_DIR:-${REPO_ROOT}/crates}"

  if [[ -z "${dir}" || ! -d "${dir}" ]]; then
    return 1
  fi
  if [[ ! "${name}" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]]; then
    return 1
  fi
  grep -rqE "(^|[^A-Za-z0-9_])fn[[:space:]]+${name}([^A-Za-z0-9_]|$)" "${dir}"
}

# Read the newest commit that touched one line of the committed doc.
#
# Only that commit is considered: print #N when its subject contains "(#N)",
# otherwise `local`. Never walk to an older commit to find a PR.
pr_for_line() {
  local line="$1"
  local subject

  if [[ -z "${REPO_ROOT}" ]]; then
    printf '%s' "—"
    return 0
  fi
  subject=$(git -C "${REPO_ROOT}" log -L "${line},${line}:${DOC_REL}" \
    --no-patch --format='%s' -n 1 2>/dev/null) || subject=""
  subject=$(printf '%s\n' "${subject}" | head -n 1)
  if [[ "${subject}" =~ \(#([0-9]+)\) ]]; then
    printf '#%s' "${BASH_REMATCH[1]}"
  else
    printf '%s' "local"
  fi
}

# Add a profile name to a comma-separated display string.
add_profile_display() {
  local cat="$1"
  local current="$2"

  if [[ -z "${current}" ]]; then
    printf '%s' "${cat}"
    return 0
  fi
  case ",${current}," in
    *",${cat},"*) printf '%s' "${current}" ;;
    *) printf '%s' "${current},${cat}" ;;
  esac
}

# Parse the document, validate every enforced row, and fill the ledger arrays.
parse_and_check() {
  ensure_work_dir
  local input="${WORK_DIR}/input.md"
  local re_heading='^#{2,4}[[:space:]]+(.*)$'
  local re_numbered='^([0-9]+(\.[0-9]+)?)([[:space:]]|$)'
  local re_sep='^:?-+:?$'
  local re_bt="^\`([^\`]+)\`$"
  local re_kani="^Kani[[:space:]]+\`([^\`]+)\`[[:space:]]*$"
  local re_p='^-P[[:space:]]+([a-z]+):[[:space:]]*(.+)$'
  local section="?"
  local in_table=0
  local ncols=0
  local rt_idx=-1
  local st_idx=-1
  local mod_idx=-1
  local ct_idx=-1
  local line_no=0
  local line rest h i status enforce rt_cell row_lbl
  local tests_disp prof_disp contract_disp entry token any_token cat name rc
  local n_total=0 n_mf=0 n_unv=0 n_err=0

  ERROR_COUNT=0
  TOTAL_ROWS=0
  MATCH_FIXED=0
  UNVERIFIED=0
  LEDGER_SECTION=()
  LEDGER_ROW=()
  LEDGER_CONTRACT=()
  LEDGER_STATUS=()
  LEDGER_TESTS=()
  LEDGER_PROFILE=()
  LEDGER_LINE=()
  local -a cells
  local -a entry_list

  while IFS= read -r line || [[ -n "${line}" ]]; do
    line_no=$((line_no + 1))

    if [[ "${line}" =~ ${re_heading} ]]; then
      h="${BASH_REMATCH[1]}"
      if [[ "${h}" =~ ${re_numbered} ]]; then
        section="§${BASH_REMATCH[1]}"
      fi
      in_table=0
      continue
    fi

    if [[ "${line}" != \|* ]]; then
      in_table=0
      continue
    fi

    rest="${line#|}"
    if [[ "${rest}" == *\| ]]; then
      rest="${rest%|}"
    fi

    if (( in_table == 0 )); then
      IFS='|' read -r -a cells <<< "${rest}"
      rt_idx=-1
      st_idx=-1
      mod_idx=-1
      ct_idx=-1
      for ((i = 0; i < ${#cells[@]}; i++)); do
        cells[i]=$(trim_cell "${cells[i]}")
        case "${cells[i]}" in
          rust_tests) rt_idx=$i ;;
          status) st_idx=$i ;;
          module) mod_idx=$i ;;
          contract) ct_idx=$i ;;
        esac
      done
      if (( rt_idx >= 0 && st_idx >= 0 )); then
        ncols=${#cells[@]}
        in_table=1
      fi
      continue
    fi

    cells=()
    i=0
    while (( i < ncols - 1 )); do
      if [[ "${rest}" == *\|* ]]; then
        cells[i]="${rest%%|*}"
        rest="${rest#*|}"
      else
        cells[i]="${rest}"
        rest=""
      fi
      i=$((i + 1))
    done
    cells[i]="${rest}"

    for ((i = 0; i < ncols; i++)); do
      cells[i]=$(trim_cell "${cells[i]}")
    done

    if [[ "${cells[0]}" =~ ${re_sep} ]]; then
      continue
    fi
    if [[ "${cells[0]}" == *'**Total**'* ]]; then
      in_table=0
      continue
    fi
    if [[ -z "${cells[0]}" ]]; then
      continue
    fi

    n_total=$((n_total + 1))
    status="${cells[$st_idx]}"
    row_lbl="${cells[0]}"
    if (( mod_idx >= 0 )) && [[ -n "${cells[$mod_idx]}" ]]; then
      row_lbl="${row_lbl}/${cells[$mod_idx]}"
    fi
    rt_cell="${cells[$rt_idx]}"
    contract_disp=""
    if (( ct_idx >= 0 )); then
      contract_disp="${cells[$ct_idx]}"
      contract_disp="${contract_disp:0:60}"
      contract_disp="${contract_disp//|/\\|}"
    fi

    enforce=0
    case "${status}" in
      match|fixed) enforce=1 ;;
      unverified) enforce=0 ;;
      mismatch)
        err "line ${line_no} ${section} row '${row_lbl}': status mismatch blocks cutover"
        n_err=$((n_err + 1))
        ;;
      *)
        err "line ${line_no} ${section} row '${row_lbl}': unknown status '${status}'"
        n_err=$((n_err + 1))
        ;;
    esac
    if (( enforce == 1 )); then
      n_mf=$((n_mf + 1))
    elif [[ "${status}" == "unverified" ]]; then
      n_unv=$((n_unv + 1))
    fi

    tests_disp=""
    prof_disp=""
    any_token=0
    entry_list=()
    if [[ -n "${rt_cell}" ]]; then
      IFS=';' read -r -a entry_list <<< "${rt_cell}"
    fi

    # Bash 3.2 treats an empty-array expansion as unbound under set -u.
    if (( ${#entry_list[@]} > 0 )); then
    for entry in "${entry_list[@]}"; do
      entry=$(trim_cell "${entry}")
      if [[ -z "${entry}" ]]; then
        continue
      fi
      if [[ "${entry}" =~ ${re_bt} ]]; then
        token="${BASH_REMATCH[1]}"
      elif [[ "${entry}" =~ ${re_kani} ]]; then
        token="${BASH_REMATCH[1]}"
      else
        if (( enforce == 1 )); then
          err "line ${line_no} ${section} row '${row_lbl}': unexpected prose '${entry}'"
          n_err=$((n_err + 1))
        fi
        continue
      fi
      any_token=$((any_token + 1))

      if [[ "${token}" =~ ${re_p} ]]; then
        cat="${BASH_REMATCH[1]}"
        name="${BASH_REMATCH[2]}"
        prof_disp=$(add_profile_display "${cat}" "${prof_disp}")
        if [[ -z "${tests_disp}" ]]; then
          tests_disp="${cat}:${name}"
        else
          tests_disp="${tests_disp}; ${cat}:${name}"
        fi
        if (( enforce == 1 )); then
          case " ${ALLOWED_PROFILES} " in
            *" ${cat} "*) ;;
            *)
              err "line ${line_no} ${section} row '${row_lbl}': invalid profile '${cat}'"
              n_err=$((n_err + 1))
              continue
              ;;
          esac
          if ! ensure_profile "${cat}"; then
            die "cannot load nextest profile '${cat}'"
          fi
          resolve_test "${cat}" "${name}"
          rc=$?
          if (( rc == 2 )); then
            err "line ${line_no} ${section} row '${row_lbl}': test '${name}' is ambiguous in -P ${cat}"
            n_err=$((n_err + 1))
          elif (( rc != 0 )); then
            err "line ${line_no} ${section} row '${row_lbl}': test '${name}' is not in -P ${cat}"
            n_err=$((n_err + 1))
          fi
        fi
      elif [[ "${token}" == -P* ]]; then
        if (( enforce == 1 )); then
          err "line ${line_no} ${section} row '${row_lbl}': malformed test token '${token}'"
          n_err=$((n_err + 1))
        fi
      else
        if [[ -z "${tests_disp}" ]]; then
          tests_disp="${token}"
        else
          tests_disp="${tests_disp}; ${token}"
        fi
        if (( enforce == 1 )) && ! resolve_kani "${token}"; then
          err "line ${line_no} ${section} row '${row_lbl}': Kani fn '${token}' not found"
          n_err=$((n_err + 1))
        fi
      fi
    done
    fi

    if (( enforce == 1 && any_token == 0 )); then
      err "line ${line_no} ${section} row '${row_lbl}': match/fixed row names no test"
      n_err=$((n_err + 1))
    fi

    LEDGER_SECTION+=("${section}")
    LEDGER_ROW+=("${row_lbl}")
    LEDGER_CONTRACT+=("${contract_disp}")
    LEDGER_STATUS+=("${status}")
    if [[ -z "${tests_disp}" ]]; then
      LEDGER_TESTS+=("—")
    else
      LEDGER_TESTS+=("${tests_disp}")
    fi
    if [[ -z "${prof_disp}" ]]; then
      LEDGER_PROFILE+=("—")
    else
      LEDGER_PROFILE+=("${prof_disp}")
    fi
    LEDGER_LINE+=("${line_no}")
  done < "${input}"

  TOTAL_ROWS=${n_total}
  MATCH_FIXED=${n_mf}
  UNVERIFIED=${n_unv}
  ERROR_COUNT=${n_err}

  if (( n_total == 0 )); then
    err "no parity rows parsed from ${DOC_SOURCE_LABEL}"
    ERROR_COUNT=$((ERROR_COUNT + 1))
  fi
  if (( ERROR_COUNT > 0 )); then
    return 1
  fi
  return 0
}

print_summary() {
  printf 'checked %d rows: %d match/fixed, %d unverified, %d errors\n' \
    "${TOTAL_ROWS}" "${MATCH_FIXED}" "${UNVERIFIED}" "${ERROR_COUNT}"
}

# Write the generated ledger atomically.
write_ledger() {
  local dir tmp i section row contract status tests profile pr

  if [[ -n "${FILE_OVERRIDE}" ]]; then
    err "--write cannot be combined with --file"
    return 1
  fi
  if [[ -z "${REPO_ROOT}" ]]; then
    err "--write requires a git repository"
    return 1
  fi
  dir="${REPO_ROOT}/docs"
  if [[ ! -d "${dir}" ]]; then
    err "docs directory not found: ${dir}"
    return 1
  fi
  if ! tmp=$(mktemp "${dir}/.PARITY-LEDGER.XXXXXX"); then
    err "cannot create a temporary ledger"
    return 1
  fi

  {
    printf '%s\n' '# PARITY-LEDGER — generated parity-test ledger'
    printf '\n'
    printf '%s\n' "Generated by \`scripts/parity-tests-verify.sh --write\`."
    printf '%s\n' '**Do not hand-edit**; re-run the script.'
    printf '%s\n' "\`PR\` is the newest commit that touched the row's line; \`#N\` when that commit's subject contains \`(#N)\`, otherwise \`local\`. It never falls back to an older PR."
    printf '\n'
    printf '%s\n' '| Section | Row | Contract | Status | Tests | Profile | PR |'
    printf '%s\n' '|---|---|---|---|---|---|---|'
    for ((i = 0; i < ${#LEDGER_SECTION[@]}; i++)); do
      section="${LEDGER_SECTION[$i]}"
      row="${LEDGER_ROW[$i]}"
      contract="${LEDGER_CONTRACT[$i]}"
      if [[ -z "${contract}" ]]; then
        contract="—"
      fi
      status="${LEDGER_STATUS[$i]}"
      tests="${LEDGER_TESTS[$i]}"
      profile="${LEDGER_PROFILE[$i]}"
      pr=$(pr_for_line "${LEDGER_LINE[$i]}")
      printf '| %s | %s | %s | %s | %s | %s | %s |\n' \
        "${section}" "${row}" "${contract}" "${status}" "${tests}" "${profile}" "${pr}"
    done
  } > "${tmp}" || {
    err "cannot write the ledger"
    rm -f "${tmp}"
    return 1
  }

  if ! chmod 0644 "${tmp}"; then
    err "cannot set ledger permissions"
    rm -f "${tmp}"
    return 1
  fi
  if ! mv "${tmp}" "${dir}/PARITY-LEDGER.md"; then
    err "cannot replace ${LEDGER_REL}"
    rm -f "${tmp}"
    return 1
  fi
  printf 'wrote %s\n' "${LEDGER_REL}"
}

run_fixture_check() {
  "${BASH:-bash}" "${SCRIPT_PATH}" --check --file "$1" --list-dir "$2" \
    --crates-dir "$3" > /dev/null 2>&1
}

# Prove that a missing test, a bad profile and prose all fail; valid passes.
selftest() {
  if ! command -v jq > /dev/null 2>&1; then
    err "selftest requires jq"
    return 1
  fi
  local fixtures="${SCRIPT_DIR}/tests/parity"
  local lists="${fixtures}/lists"
  local ambiguous_lists="${fixtures}/lists-ambiguous"
  local crates="${fixtures}/crates"
  local f out

  for f in valid.md unverified.md missing-test.md bad-profile.md prose.md \
    wrong-suffix.md empty-cell.md ambiguous.md; do
    if [[ ! -f "${fixtures}/${f}" ]]; then
      err "selftest fixture missing: ${fixtures}/${f}"
      return 1
    fi
  done
  if [[ ! -f "${ambiguous_lists}/unit.json" ]]; then
    err "selftest fixture missing: ${ambiguous_lists}/unit.json"
    return 1
  fi

  if ! run_fixture_check "${fixtures}/valid.md" "${lists}" "${crates}"; then
    err "selftest: the valid fixture did not pass"
    return 1
  fi
  if ! run_fixture_check "${fixtures}/unverified.md" "${lists}" "${crates}"; then
    err "selftest: the unverified-prose fixture did not pass"
    return 1
  fi
  if run_fixture_check "${fixtures}/missing-test.md" "${lists}" "${crates}"; then
    err "selftest: a missing test did not fail"
    return 1
  fi
  if run_fixture_check "${fixtures}/bad-profile.md" "${lists}" "${crates}"; then
    err "selftest: an invalid profile did not fail"
    return 1
  fi
  if run_fixture_check "${fixtures}/prose.md" "${lists}" "${crates}"; then
    err "selftest: prose in a match row did not fail"
    return 1
  fi
  if run_fixture_check "${fixtures}/wrong-suffix.md" "${lists}" "${crates}"; then
    err "selftest: a wrong module prefix did not fail"
    return 1
  fi
  if run_fixture_check "${fixtures}/ambiguous.md" "${ambiguous_lists}" "${crates}"; then
    err "selftest: an ambiguous suffix did not fail"
    return 1
  fi

  # An empty rust_tests cell must report the row error and a summary, not a
  # Bash 3.2 unbound-variable crash before the summary.
  if out=$("${BASH:-bash}" "${SCRIPT_PATH}" --check --file "${fixtures}/empty-cell.md" \
    --list-dir "${lists}" --crates-dir "${crates}" 2>&1); then
    err "selftest: an empty rust_tests cell did not fail"
    return 1
  fi
  if [[ "${out}" != *"match/fixed row names no test"* ]]; then
    err "selftest: an empty rust_tests cell did not report the row error"
    return 1
  fi
  if [[ "${out}" != *"checked "*"rows:"*"errors"* ]]; then
    err "selftest: an empty rust_tests cell printed no summary"
    return 1
  fi

  printf 'selftest: ok\n'
  return 0
}

parse_args() {
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --check) MODE="check"; shift ;;
      --write) MODE="write"; shift ;;
      --selftest) MODE="selftest"; shift ;;
      --file)
        if [[ $# -lt 2 ]]; then
          usage_error "--file requires a path"
        fi
        FILE_OVERRIDE="$2"
        shift 2
        ;;
      --list-dir)
        if [[ $# -lt 2 ]]; then
          usage_error "--list-dir requires a directory"
        fi
        LIST_DIR="$2"
        shift 2
        ;;
      --crates-dir)
        if [[ $# -lt 2 ]]; then
          usage_error "--crates-dir requires a directory"
        fi
        CRATES_DIR="$2"
        shift 2
        ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        usage_error "unknown option: $1"
        ;;
    esac
  done
}

main() {
  parse_args "$@"

  if [[ "${MODE}" == "selftest" ]]; then
    selftest
    exit $?
  fi

  if ! command -v jq > /dev/null 2>&1; then
    die "jq is required (the gate already requires it)"
  fi
  detect_repo
  if [[ "${MODE}" == "write" ]]; then
    if [[ -n "${FILE_OVERRIDE}" ]]; then
      usage_error "--write cannot be combined with --file"
    fi
    if [[ -z "${REPO_ROOT}" ]]; then
      die "--write requires a git repository"
    fi
    # Ledger line numbers must describe HEAD; never mix a dirty working tree
    # with HEAD attribution.
    if ! git -C "${REPO_ROOT}" diff --quiet -- "${DOC_REL}" 2>/dev/null; then
      err "commit ${DOC_REL} before --write"
      exit 2
    fi
    if ! git -C "${REPO_ROOT}" diff --cached --quiet -- "${DOC_REL}" 2>/dev/null; then
      err "commit ${DOC_REL} before --write"
      exit 2
    fi
  fi
  load_doc
  ensure_work_dir
  PROFILE_NAMES_DIR="${WORK_DIR}/lists"
  if ! mkdir -p "${PROFILE_NAMES_DIR}"; then
    die "cannot create the profile cache"
  fi

  if ! parse_and_check; then
    print_summary
    exit 1
  fi
  print_summary

  if [[ "${MODE}" == "write" ]]; then
    if ! write_ledger; then
      exit 1
    fi
    if ! parse_and_check; then
      print_summary
      exit 1
    fi
    print_summary
  fi

  exit 0
}

main "$@"
