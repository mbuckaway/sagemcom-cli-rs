#!/bin/bash
#
# Capture one redacted live-read transcript from a Sagemcom modem.
#
# Operator procedure:
#   1. Build the CLI: `cargo build --locked` or `cargo build --release`.
#   2. Create the one config file and set a rotated test password:
#      `sagemcom config init` and `sagemcom config set modem.password --stdin`.
#   3. Keep the default non-secret XPath, or pass another non-secret one.
#   4. Run this script from the repo root.
#   5. Commit the redacted transcript under docs/captures/.
#
# The script reads $XDG_CONFIG_HOME/sagemcom/config.toml (else
# ~/.config/sagemcom/config.toml) through the binary for modem.host,
# modem.user and modem.password; --host and --user override them for one run.
# It never prints the password, an auth key, the login user or an IP address
# in the transcript. It only reads values; it never issues a reboot or a
# write. `--dry-run` prints the commands and sends nothing. Agents must not
# run the live mode; the operator runs it (`PARITY.md` §5.4-§5.7).
#
# The defaults target a Sagemcom F@st 5689 on firmware 2.14.1. XMO resolves an
# alias predicate as [Alias="..."] (no @), and the leaf set is firmware-specific
# (that DeviceInfo has no plain SerialNumber), so override --xpath/--wan-xpath
# for other firmware.
#
# Usage: live-read.sh [options]
#
# Options:
#   --host URL           Set the modem URL (default: config.toml modem.host).
#   --user NAME          Set the login user (default: config.toml modem.user).
#   --xpath PATH         Set the non-secret read path
#                        (default Device/DeviceInfo/ModelName).
#   --wan-xpath PATH      Set the WAN path
#                        (default Device/IP/Interfaces/Interface[Alias="IP_DATA"]).
#   --firmware-xpath PATH Set the firmware/software path
#                        (default Device/DeviceInfo/SoftwareVersion).
#   --out PATH           Set the transcript path.
#   --binary PATH        Set the sagemcom binary.
#   --dry-run            Print the commands; send nothing.
#   --selftest           Run the offline redaction and dry-run checks.
#   --help               Show this help and exit 0.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly SCRIPT_DIR
SCRIPT_NAME="$(basename "${BASH_SOURCE[0]}")"
readonly SCRIPT_NAME
SCRIPT_PATH="${SCRIPT_DIR}/${SCRIPT_NAME}"
readonly SCRIPT_PATH
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
readonly REPO_ROOT

readonly ORACLE_API_PIN='v1.6.0 @ 3759c4c7c9d17a7d104587655f59173128aa16d1'
readonly ORACLE_CLI_PIN='2a1303c0e5c1b9fd779a87623be5ab954aae6255'
readonly DEFAULT_FIRMWARE_XPATH='Device/DeviceInfo/SoftwareVersion'
# XMO alias predicates are [Alias="..."] (no @); DeviceInfo has no plain
# SerialNumber leaf on firmware 2.14.1, so read ModelName instead.
readonly DEFAULT_XPATH='Device/DeviceInfo/ModelName'
readonly DEFAULT_WAN_XPATH='Device/IP/Interfaces/Interface[Alias="IP_DATA"]'

WORK_DIR=''

#######################################
# Print an error message to stderr.
# Arguments:
#   Error message
# Outputs:
#   Writes the message to stderr
#######################################
err() {
  printf 'ERROR: %s\n' "$*" >&2
}

#######################################
# Remove the temporary workspace on exit.
#######################################
cleanup() {
  if [[ -n "${WORK_DIR}" ]]; then
    rm -rf "${WORK_DIR}" || true
  fi
}

trap cleanup EXIT

#######################################
# Print the usage text to stdout.
#######################################
usage() {
  cat <<EOF
Usage: ${SCRIPT_NAME} [options]

Capture one redacted live-read transcript. The operator runs the live mode;
agents run --help, --dry-run and --selftest only.

Options:
  --host URL            Set the modem URL (default: config.toml modem.host).
  --user NAME           Set the login user (default: config.toml modem.user).
  --xpath PATH          Set the non-secret read path
                        (default Device/DeviceInfo/ModelName).
  --wan-xpath PATH      Set the WAN path
                        (default Device/IP/Interfaces/Interface[Alias="IP_DATA"]).
  --firmware-xpath PATH Set the firmware/software path
                        (default Device/DeviceInfo/SoftwareVersion).
  --out PATH            Set the transcript path.
  --binary PATH         Set the sagemcom binary.
  --dry-run             Print the commands; send nothing.
  --selftest            Run the offline redaction and dry-run checks.
  --help                Show this help and exit 0.

Defaults target a Sagemcom F@st 5689 on firmware 2.14.1. XMO resolves an alias
predicate as [Alias="..."] (no @), and the leaf set is firmware-specific (that
DeviceInfo has no plain SerialNumber), so use --xpath/--wan-xpath to override.

Configuration:
  The script reads \$XDG_CONFIG_HOME/sagemcom/config.toml (else
  ~/.config/sagemcom/config.toml) through the binary. Create it with
  \`sagemcom config init\`, then set modem.host, modem.user and
  \`modem.password\` with \`sagemcom config set\`.

Environment:
  SAGEMCOM_PASSWORD     Optional: replace an exact echo of this value (or of
                        SAGEMCOM_PW) with *** in the transcript. The login
                        password itself comes from config.toml.

The transcript redacts every string value whose key ends with password,
passphrase, secret, presharedkey, wepkey, pin or token, plus any 128-hex
auth key. It also masks the login user (the user: header and every --user
argument) as <redacted-user>, every IPv4 address as <redacted-ipv4> and every
IPv6 address as <redacted-ipv6>. Empty strings and the _XMO_*_WRITE_ONLY_
sentinels stay as-is.
EOF
}

#######################################
# Redact secret values and IP addresses from one text.
# Globals:
#   SAGEMCOM_PASSWORD
#   SAGEMCOM_PW
# Arguments:
#   Text to redact
# Outputs:
#   Writes the redacted text to stdout
# Returns:
#   0 on success, 1 when sed fails
#######################################
redact_text() {
  local text="$1"
  local suffix protect_wo restore_wo protect_uo restore_uo redact_expr out
  local plain_key plain_protect_wo plain_restore_wo
  local plain_protect_uo plain_restore_uo plain_redact
  local pw

  suffix='[Pp][Aa][Ss][Ss]([Ww][Oo][Rr][Dd]|[Pp][Hh][Rr][Aa][Ss][Ee])'
  suffix="${suffix}|[Ss][Ee][Cc][Rr][Ee][Tt]"
  suffix="${suffix}|[Pp][Rr][Ee][Ss][Hh][Aa][Rr][Ee][Dd][Kk][Ee][Yy]"
  suffix="${suffix}|[Ww][Ee][Pp][Kk][Ee][Yy]"
  suffix="${suffix}|[Pp][Ii][Nn]"
  suffix="${suffix}|[Tt][Oo][Kk][Ee][Nn]"
  plain_key='[^=[:space:]"]*'

  protect_wo='s/"([^"]*)"([[:space:]]*:[[:space:]]*)"_XMO_WRITE_ONLY_"'
  protect_wo="${protect_wo}/\"\\1_LIVE_READ_XMO_EXEMPT_\"\\2"
  protect_wo="${protect_wo}\"__LIVE_READ_WRITE_ONLY__\"/g"
  restore_wo='s/"([^"]*)_LIVE_READ_XMO_EXEMPT_"'
  restore_wo="${restore_wo}([[:space:]]*:[[:space:]]*)"
  restore_wo="${restore_wo}\"__LIVE_READ_WRITE_ONLY__\"/\"\\1\"\\2"
  restore_wo="${restore_wo}\"_XMO_WRITE_ONLY_\"/g"

  protect_uo='s/"([^"]*)"([[:space:]]*:[[:space:]]*)'
  protect_uo="${protect_uo}\"_XMO_UNDEFINED_WRITE_ONLY_\""
  protect_uo="${protect_uo}/\"\\1_LIVE_READ_UNDEFINED_EXEMPT_\"\\2"
  protect_uo="${protect_uo}\"__LIVE_READ_UNDEFINED_WRITE_ONLY__\"/g"
  restore_uo='s/"([^"]*)_LIVE_READ_UNDEFINED_EXEMPT_"'
  restore_uo="${restore_uo}([[:space:]]*:[[:space:]]*)"
  restore_uo="${restore_uo}\"__LIVE_READ_UNDEFINED_WRITE_ONLY__\""
  restore_uo="${restore_uo}/\"\\1\"\\2\"_XMO_UNDEFINED_WRITE_ONLY_\"/g"

  redact_expr='s/"([^"]*('
  redact_expr="${redact_expr}${suffix}"
  redact_expr="${redact_expr}))\"([[:space:]]*:[[:space:]]*)\"[^\"]+\""
  redact_expr="${redact_expr}/\"\\1\"\\4\"***\"/g"

  plain_protect_wo="s/(${plain_key}(${suffix}))"
  plain_protect_wo="${plain_protect_wo}=_XMO_WRITE_ONLY_"
  plain_protect_wo="${plain_protect_wo}/\\1_LIVE_READ_PLAIN_EXEMPT_"
  plain_protect_wo="${plain_protect_wo}=__LIVE_READ_PLAIN_WRITE_ONLY__/g"
  plain_restore_wo="s/(${plain_key})"
  plain_restore_wo="${plain_restore_wo}_LIVE_READ_PLAIN_EXEMPT_"
  plain_restore_wo="${plain_restore_wo}=__LIVE_READ_PLAIN_WRITE_ONLY__"
  plain_restore_wo="${plain_restore_wo}/\\1=_XMO_WRITE_ONLY_/g"

  plain_protect_uo="s/(${plain_key}(${suffix}))"
  plain_protect_uo="${plain_protect_uo}=_XMO_UNDEFINED_WRITE_ONLY_"
  plain_protect_uo="${plain_protect_uo}/\\1_LIVE_READ_PLAIN_UNDEFINED_EXEMPT_"
  plain_protect_uo="${plain_protect_uo}=__LR_PLAIN_UO__/g"
  plain_restore_uo="s/(${plain_key})"
  plain_restore_uo="${plain_restore_uo}_LIVE_READ_PLAIN_UNDEFINED_EXEMPT_"
  plain_restore_uo="${plain_restore_uo}=__LR_PLAIN_UO__"
  plain_restore_uo="${plain_restore_uo}/\\1=_XMO_UNDEFINED_WRITE_ONLY_/g"

  plain_redact="s/(${plain_key}(${suffix}))"
  plain_redact="${plain_redact}=([^[:space:]\"&]+)/\\1=***/g"

  if ! out="$(printf '%s' "${text}" \
    | sed -E -e "${protect_wo}" -e "${protect_uo}" \
        -e "${plain_protect_wo}" -e "${plain_protect_uo}" \
        -e "${redact_expr}" -e "${plain_redact}" \
        -e "${restore_wo}" -e "${restore_uo}" \
        -e "${plain_restore_wo}" -e "${plain_restore_uo}")"; then
    err 'redaction failed'
    return 1
  fi

  if ! out="$(printf '%s' "${out}" \
    | sed -E 's/(^|[^0-9A-Fa-f])([0-9A-Fa-f]{128})([^0-9A-Fa-f]|$)/\1***\3/g')"
  then
    err 'auth-key redaction failed'
    return 1
  fi

  pw="${SAGEMCOM_PASSWORD:-${SAGEMCOM_PW:-}}"
  if [[ -n "${pw}" ]]; then
    out="${out//"${pw}"/***}"
  fi

  if ! out="$(redact_addresses "${out}")"; then
    return 1
  fi

  printf '%s' "${out}"
}

#######################################
# Replace every IPv4 and IPv6 address with a typed placeholder.
# Globals:
#   None
# Arguments:
#   Text
# Outputs:
#   Writes the text with <redacted-ipv4>/<redacted-ipv6> to stdout
# Returns:
#   0 on success, 1 when sed fails or the mask does not converge
#######################################
redact_addresses() {
  local text="$1"
  local prev out passes ipv4_expr ipv6_expr

  # Four octets of one to three digits each. A three-part value such as the
  # firmware version 2.14.1 has no fourth octet, so it never matches.
  ipv4_expr='s/(^|[^0-9.])(([0-9]{1,3}\.){3}[0-9]{1,3})([^0-9.]|$)'
  ipv4_expr="${ipv4_expr}/\\1<redacted-ipv4>\\4/g"
  # Four or more hex groups, or any "::" form. A clock time (21:01:25) has
  # only three groups and no "::", so a timestamp never matches. The match
  # stops at the first non-hex character, so it needs no trailing boundary;
  # that also keeps the 40-hex oracle pin untouched.
  ipv6_expr='(^|[^0-9A-Fa-f:])([0-9A-Fa-f]{1,4}(:[0-9A-Fa-f]{1,4}){3,}'
  ipv6_expr="${ipv6_expr}|[0-9A-Fa-f]{1,4}(:[0-9A-Fa-f]{1,4})*::"
  ipv6_expr="${ipv6_expr}[0-9A-Fa-f]{1,4}(:[0-9A-Fa-f]{1,4})*"
  ipv6_expr="${ipv6_expr}|[0-9A-Fa-f]{1,4}(:[0-9A-Fa-f]{1,4})*::"
  ipv6_expr="${ipv6_expr}|::[0-9A-Fa-f]{1,4}(:[0-9A-Fa-f]{1,4})*)"
  ipv6_expr="s/${ipv6_expr}/\\1<redacted-ipv6>/g"

  # The leading boundary character is consumed, so two addresses separated by
  # one character ("a,b") need a second pass. Repeat until the text is stable;
  # the placeholders hold no octets or colons, so the loop always converges.
  prev="${text}"
  for ((passes = 0; passes < 16; passes++)); do
    if ! out="$(printf '%s' "${prev}" \
      | sed -E -e "${ipv4_expr}" -e "${ipv6_expr}")"; then
      err 'address redaction failed'
      return 1
    fi
    if [[ "${out}" == "${prev}" ]]; then
      printf '%s' "${out}"
      return 0
    fi
    prev="${out}"
  done
  err 'address redaction did not converge'
  return 1
}

#######################################
# Mask the login user in one transcript text.
# Arguments:
#   Text
# Outputs:
#   Writes the text with <redacted-user> to stdout
# Returns:
#   0 on success, 1 when sed fails
#######################################
redact_user() {
  local text="$1"
  # The password can equal the user name, so mask the user: header and every
  # --user argument (quoted or not) as well.
  if ! printf '%s' "${text}" | sed -E \
    -e 's/--user[[:space:]]+"[^"]*"/--user <redacted-user>/g' \
    -e "s/--user[[:space:]]+'[^']*'/--user <redacted-user>/g" \
    -e 's/--user[[:space:]]+([^[:space:]\\]|\\.)+/--user <redacted-user>/g' \
    -e 's/^user:[[:space:]]*.*$/user: <redacted-user>/'; then
    err 'user redaction failed'
    return 1
  fi
}

#######################################
# Render the final transcript: mask addresses and the login user.
# Globals:
#   None
# Arguments:
#   Transcript text
# Outputs:
#   Writes the redacted transcript to stdout
# Returns:
#   0 on success, 1 when a mask fails
#######################################
redact_transcript() {
  local text="$1"
  local out

  if ! out="$(redact_addresses "${text}")"; then
    return 1
  fi
  if ! out="$(redact_user "${out}")"; then
    return 1
  fi
  printf '%s' "${out}"
}

#######################################
# Print one command; the password is never on the command line.
# Arguments:
#   Label, then the command and its arguments
# Outputs:
#   Writes the formatted command to stdout
#######################################
print_command() {
  local label="$1"
  local arg
  shift
  printf '[dry-run] %s\n' "${label}"
  printf '  %q' "$1"
  shift
  for arg in "$@"; do
    printf ' %q' "${arg}"
  done
  printf '\n'
}

#######################################
# Format one command without the password.
# Arguments:
#   Command and its arguments
# Outputs:
#   Writes the formatted command to stdout
#######################################
format_command() {
  local arg
  printf '%s' "$1"
  shift
  for arg in "$@"; do
    printf ' %q' "${arg}"
  done
}

#######################################
# Return the binary to print in dry-run.
# Outputs:
#   Writes the chosen binary path to stdout
#######################################
display_binary() {
  local candidate
  if [[ -n "${1}" ]]; then
    printf '%s' "${1}"
    return 0
  fi
  for candidate in "${REPO_ROOT}/target/debug/sagemcom" \
                   "${REPO_ROOT}/target/release/sagemcom"; do
    if [[ -x "${candidate}" ]]; then
      printf '%s' "${candidate}"
      return 0
    fi
  done
  if command -v sagemcom >/dev/null 2>&1; then
    command -v sagemcom
    return 0
  fi
  printf '%s' 'target/debug/sagemcom'
}

#######################################
# Resolve and check the binary for the live mode.
# Arguments:
#   The --binary value, or the empty string
# Outputs:
#   Writes the executable path to stdout
# Returns:
#   0 on success, 1 when no executable exists
#######################################
resolve_binary() {
  local given="$1"
  local candidate
  if [[ -n "${given}" ]]; then
    if [[ "${given}" == */* ]]; then
      if [[ ! -x "${given}" ]]; then
        err "binary is not executable: ${given}"
        return 1
      fi
      printf '%s' "${given}"
      return 0
    fi
    if ! command -v "${given}" >/dev/null 2>&1; then
      err "binary not found on PATH: ${given}"
      return 1
    fi
    command -v "${given}"
    return 0
  fi
  for candidate in "${REPO_ROOT}/target/debug/sagemcom" \
                   "${REPO_ROOT}/target/release/sagemcom"; do
    if [[ -x "${candidate}" ]]; then
      printf '%s' "${candidate}"
      return 0
    fi
  done
  if command -v sagemcom >/dev/null 2>&1; then
    command -v sagemcom
    return 0
  fi
  err 'no sagemcom binary; build target/debug/sagemcom or set --binary'
  return 1
}

#######################################
# Read one value from config.toml through the binary.
# Arguments:
#   Binary path, dotted key
# Outputs:
#   Writes the value to stdout
# Returns:
#   0 on success, 1 when the file cannot be read
#######################################
config_value() {
  local bin="$1"
  local key="$2"
  local value
  if ! value="$("${bin}" config get "${key}")"; then
    err "cannot read ${key} from config.toml; run 'sagemcom config doctor'"
    return 1
  fi
  printf '%s' "${value}"
}

#######################################
# Print the commands for a dry run.
# Globals:
#   host, user, xpath, wan_xpath, firmware_xpath, out
# Arguments:
#   Binary path to print
# Outputs:
#   Writes the commands to stdout; sends nothing
#######################################
show_dry_run() {
  local bin="$1"
  local -a base=("${bin}")
  if [[ -n "${host}" ]]; then base+=(--host "${host}"); fi
  if [[ -n "${user}" ]]; then base+=(--user "${user}"); fi
  printf 'dry-run: no network call; the binary is not invoked\n'
  printf 'password: <redacted> (config.toml)\n'
  print_command 'step 1: login (SHA512) + firmware/software read' \
    "${base[@]}" get "${firmware_xpath}"
  print_command 'step 2: login (SHA512) + requested xpath read' \
    "${base[@]}" get "${xpath}"
  print_command 'step 3: login (SHA512) + WAN xpath read' \
    "${base[@]}" get "${wan_xpath}"
  printf 'dry-run: transcript would be written to %s\n' "${out}"
}

#######################################
# Run the three live reads and write the transcript.
# Globals:
#   host, user, xpath, wan_xpath, firmware_xpath, out, WORK_DIR
# Arguments:
#   Binary path
# Returns:
#   0 when every step succeeds, 1 otherwise
#######################################
run_live() {
  local bin="$1"
  local transcript status i overall
  local out_file err_file stdout stderr cmd_text
  local -a labels=()
  local -a xpaths=()
  local -a base=("${bin}")
  local -a cmd=()

  labels=('firmware/software version' 'requested xpath' 'WAN xpath')
  xpaths=("${firmware_xpath}" "${xpath}" "${wan_xpath}")
  if [[ -n "${host}" ]]; then base+=(--host "${host}"); fi
  if [[ -n "${user}" ]]; then base+=(--user "${user}"); fi

  if ! WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/live-read.XXXXXX")"; then
    err 'cannot create a temporary directory'
    return 1
  fi

  transcript="live-read transcript - sagemcom-cli-rs
oracle pins (docs/PINS.md):
  python-sagemcom-api ${ORACLE_API_PIN}
  saltrouter-cli ${ORACLE_CLI_PIN}
run (UTC): $(date -u +%Y-%m-%dT%H:%M:%SZ)
host: ${host:-<from config.toml>}
user: ${user:-<from config.toml>}
binary: ${bin}
password: <redacted> (config.toml)
note: each step runs logIn (SHA512) then getValue.
"
  overall=0
  for i in 0 1 2; do
    out_file="${WORK_DIR}/out.${i}"
    err_file="${WORK_DIR}/err.${i}"
    status=0
    cmd=("${base[@]}" get "${xpaths[$i]}")
    if "${cmd[@]}" >"${out_file}" 2>"${err_file}"; then
      status=0
    else
      status=$?
    fi
    if (( status != 0 )); then
      overall=1
    fi
    if ! stdout="$(<"${out_file}")"; then
      err "cannot read the stdout of step $((i + 1))"
      return 1
    fi
    if ! stderr="$(<"${err_file}")"; then
      err "cannot read the stderr of step $((i + 1))"
      return 1
    fi
    if ! stdout="$(redact_text "${stdout}")"; then
      return 1
    fi
    if ! stderr="$(redact_text "${stderr}")"; then
      return 1
    fi
    cmd_text="$(format_command "${cmd[@]}")"
    transcript="${transcript}
step $((i + 1)): ${labels[$i]}
xpath: ${xpaths[$i]}
command: ${cmd_text}
exit status: ${status}
stdout:
${stdout}
stderr:
${stderr}
"
  done

  if ! transcript="$(redact_transcript "${transcript}")"; then
    return 1
  fi

  if ! mkdir -p "$(dirname "${out}")"; then
    err "cannot create the transcript directory for ${out}"
    return 1
  fi
  if ! printf '%s\n' "${transcript}" > "${out}"; then
    err "cannot write the transcript: ${out}"
    return 1
  fi
  if (( overall != 0 )); then
    err "one or more reads failed; transcript written to ${out}"
    return 1
  fi
  printf 'transcript written to %s\n' "${out}"
  return 0
}

#######################################
# Check that one text contains one needle.
# Arguments:
#   Text, needle, label
# Returns:
#   0 on success, 1 on failure
#######################################
selftest_contains() {
  local text="$1"
  local needle="$2"
  local label="$3"
  if [[ "${text}" == *"${needle}"* ]]; then
    printf 'ok: %s\n' "${label}"
    return 0
  fi
  printf 'FAIL: %s (missing %s)\n' "${label}" "${needle}" >&2
  return 1
}

#######################################
# Check that one text does not contain one needle.
# Arguments:
#   Text, needle, label
# Returns:
#   0 on success, 1 on failure
#######################################
selftest_not_contains() {
  local text="$1"
  local needle="$2"
  local label="$3"
  if [[ "${text}" != *"${needle}"* ]]; then
    printf 'ok: %s\n' "${label}"
    return 0
  fi
  printf 'FAIL: %s\n' "${label}" >&2
  return 1
}

#######################################
# Check that one exit status is zero.
# Arguments:
#   Status, label
# Returns:
#   0 when the status is zero, 1 otherwise
#######################################
selftest_status() {
  local status="$1"
  local label="$2"
  if (( status == 0 )); then
    printf 'ok: %s\n' "${label}"
    return 0
  fi
  printf 'FAIL: %s (status %s)\n' "${label}" "${status}" >&2
  return 1
}

#######################################
# Run the offline self-test.
# Globals:
#   SCRIPT_PATH
# Returns:
#   0 when every assertion passes, 1 otherwise
#######################################
run_selftest() {
  local tmp_dir status output redacted secret hex128 sample pin40
  local failures=0
  local fake
  if ! tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/live-read-test.XXXXXX")"; then
    err 'selftest: cannot create a temporary directory'
    return 1
  fi
  fake="${tmp_dir}/sagemcom-fake"
  {
    printf '#!/bin/sh\n'
    printf 'touch %q\n' "${tmp_dir}/invoked"
    printf 'exit 9\n'
  } > "${fake}"
  chmod +x "${fake}"

  status=0
  if "${SCRIPT_PATH}" --help >"${tmp_dir}/help.out" 2>&1; then
    status=0
  else
    status=$?
  fi
  if ! selftest_status "${status}" '--help exits 0'; then
    failures=$((failures + 1))
  fi
  output="$(<"${tmp_dir}/help.out")"
  if ! selftest_contains "${output}" 'Usage:' '--help prints usage'; then
    failures=$((failures + 1))
  fi

  rm -f "${tmp_dir}/invoked" "${tmp_dir}/dry-transcript.txt"
  status=0
  if "${SCRIPT_PATH}" --dry-run --binary "${fake}" \
    --out "${tmp_dir}/dry-transcript.txt" \
    >"${tmp_dir}/dry.out" 2>&1; then
    status=0
  else
    status=$?
  fi
  if ! selftest_status "${status}" '--dry-run exits 0'; then
    failures=$((failures + 1))
  fi
  if [[ ! -e "${tmp_dir}/invoked" ]]; then
    printf 'ok: --dry-run does not invoke the binary\n'
  else
    printf 'FAIL: --dry-run invoked the binary\n' >&2
    failures=$((failures + 1))
  fi
  if [[ ! -e "${tmp_dir}/dry-transcript.txt" ]]; then
    printf 'ok: --dry-run writes no transcript\n'
  else
    printf 'FAIL: --dry-run wrote a transcript\n' >&2
    failures=$((failures + 1))
  fi
  output="$(<"${tmp_dir}/dry.out")"
  if ! selftest_contains "${output}" '<redacted>' \
    '--dry-run redacts the password'; then
    failures=$((failures + 1))
  fi
  if ! selftest_contains "${output}" \
    'get Device/DeviceInfo/ModelName' '--dry-run prints the xpath'; then
    failures=$((failures + 1))
  fi
  if ! selftest_contains "${output}" \
    'Device/IP/Interfaces/Interface' '--dry-run prints the WAN xpath'; then
    failures=$((failures + 1))
  fi
  if ! selftest_contains "${output}" 'IP_DATA' \
    '--dry-run prints the WAN alias'; then
    failures=$((failures + 1))
  fi
  if ! selftest_not_contains "${output}" '[@Alias=' \
    '--dry-run drops the @Alias predicate'; then
    failures=$((failures + 1))
  fi
  if ! selftest_not_contains "${output}" 'Device/DeviceInfo/SerialNumber' \
    '--dry-run drops the SerialNumber default'; then
    failures=$((failures + 1))
  fi
  if ! selftest_contains "${output}" 'config.toml' \
    '--dry-run names the config file'; then
    failures=$((failures + 1))
  fi
  if ! selftest_not_contains "${output}" 'SAGEMCOM_PASSWORD' \
    '--dry-run reads no password from the environment'; then
    failures=$((failures + 1))
  fi

  status=0
  if "${SCRIPT_PATH}" --dry-run --binary /nonexistent/sagemcom \
    >"${tmp_dir}/missing.out" 2>&1; then
    status=0
  else
    status=$?
  fi
  if ! selftest_status "${status}" \
    '--dry-run works with a missing binary'; then
    failures=$((failures + 1))
  fi

  secret='selftest-secret-value'
  hex128="$(printf 'a%.0s' {1..128})"
  pin40="${ORACLE_API_PIN##* }"
  sample='{"password":"'"${secret}"'","PassPhrase":"x","pin":"4321"'
  sample="${sample}"',"auth-key":"'"${hex128}"'","empty":""'
  sample="${sample}"',"wo":"_XMO_WRITE_ONLY_"'
  sample="${sample}"',"uo":"_XMO_UNDEFINED_WRITE_ONLY_"}'
  sample="${sample}
password=${secret}
pin=_XMO_WRITE_ONLY_
token=_XMO_UNDEFINED_WRITE_ONLY_"
  redacted=''
  if ! redacted="$(SAGEMCOM_PASSWORD='' SAGEMCOM_PW='' \
    redact_text "${sample}")"; then
    printf 'FAIL: redaction function\n' >&2
    failures=$((failures + 1))
  else
    if ! selftest_contains "${redacted}" '"password":"***"' \
      'redaction masks password'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" 'password=***' \
      'redaction masks a password= value'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" '"PassPhrase":"***"' \
      'redaction is case-insensitive'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" '"pin":"***"' \
      'redaction masks pin'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" '"auth-key":"***"' \
      'redaction masks a 128-hex auth key'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" '"empty":""' \
      'redaction keeps an empty value'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" '"_XMO_WRITE_ONLY_"' \
      'redaction keeps the write-only sentinel'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" \
      '"_XMO_UNDEFINED_WRITE_ONLY_"' \
      'redaction keeps the undefined sentinel'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" 'pin=_XMO_WRITE_ONLY_' \
      'redaction keeps a plain write-only sentinel'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" \
      'token=_XMO_UNDEFINED_WRITE_ONLY_' \
      'redaction keeps a plain undefined sentinel'; then
      failures=$((failures + 1))
    fi
    if ! selftest_not_contains "${redacted}" "${secret}" \
      'redaction removes the secret'; then
      failures=$((failures + 1))
    fi
    if ! selftest_not_contains "${redacted}" "${hex128}" \
      'redaction removes the auth key'; then
      failures=$((failures + 1))
    fi
  fi

  # Addresses and the login user: a device whose password equals the user name
  # must not leak either, and a WAN payload carries public addresses. The
  # values are documentation ranges (RFC 5737), never a real LAN.
  sample='{"IPv4Addresses":[{"IPAddress":"192.0.2.10"}'
  sample="${sample}"',"IPGateway":"198.51.100.1"}'
  sample="${sample}"',"IPv6Addresses":[{"IPAddress":"2001:db8::1"}'
  sample="${sample}"',{"IPAddress":"fe80::1"}]}'
  sample="${sample}
user: admin
host: http://192.0.2.1
command: sagemcom --host http://192.0.2.1 --user admin get X
run (UTC): 2026-12-06T21:01:25Z
lifetime: 2026-12-12T15:34:19-0500
version: 2.14.1
pin: v1.6.0 @ 3759c4c7c9d17a7d104587655f59173128aa16d1"
  redacted=''
  if ! redacted="$(SAGEMCOM_PASSWORD='' SAGEMCOM_PW='' \
    redact_transcript "${sample}")"; then
    printf 'FAIL: transcript redaction function\n' >&2
    failures=$((failures + 1))
  else
    if ! selftest_contains "${redacted}" 'host: http://<redacted-ipv4>' \
      'transcript masks the host IPv4 address'; then
      failures=$((failures + 1))
    fi
    if ! selftest_not_contains "${redacted}" '192.0.2.10' \
      'transcript removes an IPv4 address'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" '<redacted-ipv6>' \
      'transcript masks an IPv6 address'; then
      failures=$((failures + 1))
    fi
    if ! selftest_not_contains "${redacted}" '2001:db8::1' \
      'transcript removes a global IPv6 address'; then
      failures=$((failures + 1))
    fi
    if ! selftest_not_contains "${redacted}" 'fe80::1' \
      'transcript removes a link-local IPv6 address'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" 'user: <redacted-user>' \
      'transcript masks the user header'; then
      failures=$((failures + 1))
    fi
    if ! selftest_not_contains "${redacted}" 'user: admin' \
      'transcript removes the user header value'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" '--user <redacted-user>' \
      'transcript masks the --user argument'; then
      failures=$((failures + 1))
    fi
    if ! selftest_not_contains "${redacted}" '--user admin' \
      'transcript removes the --user value'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" '2026-12-06T21:01:25Z' \
      'transcript keeps the UTC timestamp'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" '15:34:19' \
      'transcript keeps a clock time'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" 'version: 2.14.1' \
      'transcript keeps the version'; then
      failures=$((failures + 1))
    fi
    if ! selftest_contains "${redacted}" "${pin40}" \
      'transcript keeps the 40-hex oracle pin'; then
      failures=$((failures + 1))
    fi
  fi

  redacted=''
  if ! redacted="$(SAGEMCOM_PASSWORD='' SAGEMCOM_PW='' redact_text \
    '"IPAddress":"198.51.100.145","IPGateway":"198.51.100.1"')"; then
    printf 'FAIL: value address redaction function\n' >&2
    failures=$((failures + 1))
  else
    if ! selftest_contains "${redacted}" '<redacted-ipv4>' \
      'value redaction masks an IPv4 address'; then
      failures=$((failures + 1))
    fi
    if ! selftest_not_contains "${redacted}" '198.51.100.145' \
      'value redaction removes an IPv4 address'; then
      failures=$((failures + 1))
    fi
  fi

  rm -rf "${tmp_dir}"
  if (( failures != 0 )); then
    err "selftest: ${failures} assertion(s) failed"
    return 1
  fi
  printf 'selftest: all assertions passed\n'
  return 0
}

#######################################
# Parse the flags and run the chosen mode.
# Arguments:
#   Command-line arguments
# Returns:
#   0 on success, 1 on a runtime failure, 2 on a usage error
#######################################
main() {
  local host=''
  local user=''
  local xpath="${DEFAULT_XPATH}"
  local wan_xpath="${DEFAULT_WAN_XPATH}"
  local firmware_xpath="${DEFAULT_FIRMWARE_XPATH}"
  local out=''
  local binary=''
  local do_dry_run=false
  local do_selftest=false
  local bin

  while [[ $# -gt 0 ]]; do
    case "$1" in
      --host)
        if [[ $# -lt 2 ]]; then
          err 'missing value for --host'
          return 2
        fi
        host="$2"
        shift 2
        ;;
      --user)
        if [[ $# -lt 2 ]]; then
          err 'missing value for --user'
          return 2
        fi
        user="$2"
        shift 2
        ;;
      --xpath)
        if [[ $# -lt 2 ]]; then
          err 'missing value for --xpath'
          return 2
        fi
        xpath="$2"
        shift 2
        ;;
      --wan-xpath)
        if [[ $# -lt 2 ]]; then
          err 'missing value for --wan-xpath'
          return 2
        fi
        wan_xpath="$2"
        shift 2
        ;;
      --firmware-xpath)
        if [[ $# -lt 2 ]]; then
          err 'missing value for --firmware-xpath'
          return 2
        fi
        firmware_xpath="$2"
        shift 2
        ;;
      --out)
        if [[ $# -lt 2 ]]; then
          err 'missing value for --out'
          return 2
        fi
        out="$2"
        shift 2
        ;;
      --binary)
        if [[ $# -lt 2 ]]; then
          err 'missing value for --binary'
          return 2
        fi
        binary="$2"
        shift 2
        ;;
      --dry-run)
        do_dry_run=true
        shift
        ;;
      --selftest)
        do_selftest=true
        shift
        ;;
      --help|-h)
        usage
        return 0
        ;;
      *)
        err "unknown option: $1"
        usage >&2
        return 2
        ;;
    esac
  done

  if [[ -z "${out}" ]]; then
    out="docs/captures/live-read-$(date +%Y%m%dT%H%M%S).txt"
  fi

  if [[ "${do_selftest}" == true ]]; then
    if ! run_selftest; then
      return 1
    fi
    return 0
  fi

  if [[ "${do_dry_run}" == true ]]; then
    show_dry_run "$(display_binary "${binary}")"
    return 0
  fi

  if ! bin="$(resolve_binary "${binary}")"; then
    return 1
  fi
  if [[ -z "${host}" ]]; then
    host="$(config_value "${bin}" modem.host)" || return 1
  fi
  if [[ -z "${user}" ]]; then
    user="$(config_value "${bin}" modem.user)" || return 1
  fi
  if ! run_live "${bin}"; then
    return 1
  fi
  return 0
}

main "$@"
