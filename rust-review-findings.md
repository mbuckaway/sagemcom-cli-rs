# Rust review — RE4 actions, logs and WAN status

Date: 2026-12-06 · Branch: `topic/re4-actions-logs-wan` · Project: `cargo-workspace`, async
Reviewers: standards+ownership (Phase 1–2), security (3), performance (4a), simplification (4c),
test-quality (5). Read-only review; fixes applied afterwards in the same branch.

## Totals

| Phase | critical | high | medium | low |
|---|---:|---:|---:|---:|
| 1–2 standards / ownership / type safety | 0 | 0 | 1 | 1 |
| 3 error handling / security | 0 | 1 | 1 | 0 |
| 4a performance | 0 | 0 | 0 | 1 |
| 4c simplification | 0 | 0 | 0 | 2 |
| 5 test quality / coverage | 0 | 1 | 5 | 1 |
| **Total** | **0** | **2** | **7** | **5** |

## Findings and resolution

| # | Severity | Category | Where | Resolution |
|---|---|---|---|---|
| 1 | MEDIUM | duplicate protocol const | `action.rs` speed-test xpath vs `client.rs::SPEED_TEST_XPATH` | **FIXED**: one `pub(crate) const` in `action.rs`, used by both |
| 2 | LOW | clone-to-satisfy-borrowck | `client.rs::get_wan_status` `.cloned()` | **FIXED**: `get_mut(..).map(Value::take)` |
| 3 | HIGH | decode-before-status | `client.rs::get_logs` second GET | **NEEDS_REVIEW (approved parity)**: the oracle returns `session.get(...).text()` with no status check (`client.py:878-880`); the plan and PARITY record body-return-on-non-200 as intentional. The caller gets the body for every status. |
| 4 | MEDIUM | missing-input-validation | `client.rs::get_logs` device-supplied URI | **FIXED**: `is_origin_relative_uri` rejects a non-`/` URI, `//`, and `://`; recorded as a security deviation in the PARITY row |
| 5 | LOW | unnecessary-clone | `client.rs::get_logs` body conversion | **FIXED**: `String::from_utf8` reuses the buffer, lossy only on invalid UTF-8 |
| 6 | LOW | needless data model | `tests/logs_second_get.rs::RequestHead` | **FIXED**: `parse_head` populates the recorded request directly |
| 7 | LOW | speculative-generality | `models.rs::WanStatus` serde aliases | **FIXED**: unreachable aliases dropped; `rename` + `default` kept |
| 8 | HIGH | vacuous assertion | `retry/tests.rs::retry_policy_matrix` | **Not reproducible**: `retry/tests.rs:58-84` asserts both attempt counts and delays for every policy/error pair; the finding does not stand |
| 9 | MEDIUM | multi-act test | new reboot/speed/log tests | **FIXED**: split into one-Act tests; contract names retained and new names added |
| 10 | MEDIUM | missing branch test | `client.rs::get_logs` non-trigger error | **FIXED**: `api_logs_non_trigger_error_propagates` |
| 11 | MEDIUM | mock-internal-logic | hand-rolled `RecordingTransport` | **OUT_OF_SCOPE**: the repo-wide seam since RE0; changing it is a project decision, not RE4 |
| 12 | MEDIUM | inline test module location | `tests/logs_second_get.rs` | **OUT_OF_SCOPE**: matches the existing flat `tests/*.rs` layout and nextest profiles |
| 13 | LOW | test naming | new tests use `api_*`/`model_*` | **OUT_OF_SCOPE**: the PARITY-cited naming contract |
| 14 | MEDIUM | unnecessary `bool` parameter | `run_speed_test(bool)` | **OUT_OF_SCOPE**: mirrors the oracle signature and the existing `get_hosts(bool)` pattern |

## Stage-2 re-validation

| Step | Status |
|---|---|
| `cargo fmt --all --check` | PASS |
| `cargo clippy --workspace --all-targets --locked -D warnings` | PASS |
| `RUSTDOCFLAGS="-D warnings" cargo doc` | PASS |
| `cargo nextest run -P unit` | PASS — 421 |
| `cargo nextest run -P integration` | PASS — 30 |
| llvm-cov line / branch | see the PR body (≥ 90/90) |
| `gitleaks` / `cargo deny` / `cargo audit` / `cargo machete` / `cargo hack` | PASS |
| `./scripts/fixtures-verify.sh` | PASS — 15 fixtures |
| operator script `--help` / `--dry-run` / refusals | PASS |

## Final status

**PRODUCTION READY for the mocked surface.** One HIGH remains open by design: the logs
second-GET status handling is oracle parity, recorded in `docs/PARITY.md` §3.1. The live reboot
acceptance remains operator-only and unexecuted (carried `BLOCKING:`).

---

# Rust review — RE5 action primitive and public API

Date: 2026-12-07 · Branch: `topic/re5-action-primitive-public-api` · Project: `cargo-workspace`, async
Reviewers: standards+ownership (Phase 1–2), security (3), performance (4a), simplification (4c),
test-quality (5). Read-only review; fixes applied afterwards in the same branch.

## Totals

| Phase | critical | high | medium | low |
|---|---:|---:|---:|---:|
| 1–2 standards / ownership / type safety | 0 | 0 | 1 | 4 |
| 3 error handling / security | 0 | 0 | 3 | 1 |
| 4a performance | 0 | 0 | 1 | 1 |
| 4c simplification | 0 | 0 | 0 | 4 |
| 5 test quality / coverage | 0 | 0 | 2 | 4 |
| **Total** | **0** | **0** | **7** | **14** |

One further NOTE (the doctest vs RS-21 rule) is recorded in the table, not counted as a defect.

## Findings and resolution

| # | Severity | Category | Where | Resolution |
|---|---|---|---|---|
| 1 | MEDIUM | terminal session not cleared | `client.rs::send_batch_with_relogin` | **FIXED**: reset the session before returning the terminal session error; the first error now uses `reset_after_invalid_session()` |
| 2 | MEDIUM | terminal session mapped to `Unknown` | `errors.rs::from_error_description` | **FIXED**: all four session descriptions map to `ApiError::InvalidSession`, so the typed re-login trigger is preserved |
| 3 | MEDIUM | short reply truncates outcomes | `client.rs::execute_actions` | **FIXED**: a length mismatch is `ApiError::Protocol` (`RD-8`, `request_short_reply_is_protocol`) |
| 4 | MEDIUM | non-numeric code treated as success | `action.rs::is_action_error` | **FIXED**: any present code that is not the numeric success code is an error; test added |
| 5 | MEDIUM | action clone per batch | `client.rs::execute_actions` / `to_wire` | **CARRY**: the envelope owns `WireAction`; a 90-action batch pays two clone passes, bounded and cold |
| 6 | MEDIUM | missing branch test (success code) | `action/tests.rs` | **FIXED**: `is_action_error_success_code_is_not_error` |
| 7 | MEDIUM | missing branch test (no description) | `client/tests.rs` | **FIXED**: `get_many_missing_description_is_unknown` |
| 8 | LOW | dead `to_wire(Some(id))` | `action.rs::to_wire` | **FIXED**: `to_wire()` sets `id: None`; the envelope assigns ids |
| 9 | LOW | owned rpc xpath argument | `action.rs::Action::rpc` | **FIXED**: takes `Option<&str>` |
| 10 | LOW | needless `&i64` | `action.rs::add_child_parameters` | **FIXED**: takes `Option<i64>` |
| 11 | LOW | duplicated empty object | `action.rs::rpc_parameters` | **FIXED**: uses `empty_object()` |
| 12 | LOW | stale module doc | `action.rs` module doc | **FIXED**: names the raw action surface |
| 13 | LOW | duplicated order test | `action/tests.rs::action_order_is_wire_order` | **FIXED**: uses `AddChild` with a uid, a distinct multi-field order case |
| 14 | LOW | missing zero-key boundary | `action/tests.rs::unwrap_value` | **FIXED**: `unwrap_value_empty_object` |
| 15 | LOW | missing exact-90 boundary | `client/tests.rs::get_many` | **FIXED**: `get_many_exactly_ninety` |
| 16 | LOW | missing "Ok" batch arm | `client.rs::is_batch_success` | **FIXED**: `request_ok_description_batch` |
| 17 | LOW | uncapped reply body | `transport.rs::parse_json_lenient` | **CARRY**: pre-existing `response.bytes()`; a cap is a transport-policy change for a later epic |
| 18 | LOW | request clone per retry attempt | `retry::run` | **CARRY**: pre-existing; `RetryPolicy::None` still copies the body once |
| 19 | LOW | single-use helpers | `action.rs::error_outcome` family | **DELIBERATE**: the split keeps `parse_outcome` under the cognitive-complexity gate and each helper is tested |
| 20 | LOW | test-only builders | `Action::set_value`/`add_child`/… | **DELIBERATE**: RT53 mandates the builder surface; the CLI/daemon consume it in RE7/RE8/RE11 |
| 21 | LOW | Phase 0 bundled in the PR | commit `e4dbc81` | **DELIBERATE**: the owner forbids a docs-only PR; the audit remediation rides the epic PR |
| 22 | NOTE | doctest vs RS-21 | `crates/sagemcom-api/README.md` | **DELIBERATE**: the RE5 sheet mandates a runnable doctest; RS-21 is recorded as a project-level exception |

## Stage-2 re-validation

| Step | Status |
|---|---|
| `cargo fmt --all --check` | PASS |
| `cargo clippy --workspace --all-targets --locked -D warnings` | PASS |
| `RUSTDOCFLAGS="-D warnings" cargo doc` | PASS |
| `cargo nextest run -P unit` | PASS — 473 |
| `cargo nextest run -P integration` | PASS — 30 |
| `cargo test --doc --workspace --locked` | PASS — 1 (README) |
| llvm-cov line / branch | PASS — 97.80 % / 93.79 % |
| `gitleaks` / `cargo deny` / `cargo audit` / `cargo machete` / `cargo hack` | PASS |
| `./scripts/fixtures-verify.sh` | PASS — 15 fixtures |

## Final status

**PRODUCTION READY for the mocked surface.** No HIGH finding. The §4.5 `rpc` row stays
`unverified` until RE8's `cmd_rpc` lands, and the live reboot acceptance remains operator-only
and unexecuted (carried `BLOCKING:`).

---

# Rust review — RE6 CLI framework, output, config and cache

Date: 2026-12-07 · Branch: `topic/re6-cli-framework` · Project: `cargo-workspace`, async
Reviewers: standards+ownership (Phase 1–2), security (3), performance (4a), simplification (4c),
test-quality (5). Read-only review; fixes applied afterwards in the same branch.

## Totals

| Phase | critical | high | medium | low |
|---|---:|---:|---:|---:|
| 1–2 standards / ownership / type safety | 0 | 0 | 0 | 1 |
| 3 error handling / security | 0 | 0 | 0 | 0 |
| 4a performance | 0 | 0 | 2 | 0 |
| 4c simplification | 0 | 0 | 0 | 1 |
| 5 test quality / coverage | 0 | 0 | 0 | 1 |
| **Total** | **0** | **0** | **2** | **2** |

## Findings and resolution

| # | Severity | Category | Where | Resolution |
|---|---|---|---|---|
| 1 | MEDIUM | pipeline clones | `output.rs::emit` stage chain | **CARRY (RE7/RE8)**: each stage clones the value once; no behaviour bug, the pipeline is cold and the clone is bounded per row |
| 2 | MEDIUM | transport rebuild | `cli.rs::build_transport` per command | **CARRY (RE7/RE8)**: every command builds a fresh client and transport; no behaviour bug, each CLI run serves one command |
| 3 | LOW | type placement | `cli.rs::Format`, `cli.rs::CliError` | **CARRY (RE7/RE8)**: both live in `cli.rs` rather than a module of their own; no behaviour bug, and moving them widens the diff without changing a contract |
| 4 | LOW | test naming | `cache/tests.rs::cache_key_hmac` | **CARRY (RE7/RE8)**: the name marks RD-2's keyed-HMAC contract rather than the behaviour; no behaviour bug, and renaming it breaks the `PARITY.md` §7.1 citation |

## Final status

**PRODUCTION READY for the mocked surface.** No HIGH finding and no behaviour bug; the four
simplification/performance items are carried to RE7/RE8, where the read and write surfaces exercise
the pipeline and the client construction at scale.

---

# Rust review — RE7 (topic/re7-cli-read-surface)

Date: 2026-12-08 · Branch: `topic/re7-cli-read-surface` · Project: `cargo-workspace`, async
Reviewers: standards+ownership (Phase 1–2), security (3), performance (4a), simplification (4c),
test-quality (5). Read-only review of `git diff main…HEAD` (the 70-command read half: the flat and
grouped read leaves, `get`/`tree`/`describe`/`commands`/`paths`, and the two parity suites); fixes
applied afterwards in the same branch and re-reviewed in Stage 2.

## Totals

| Phase | critical | high | medium | low |
|---|---:|---:|---:|---:|
| 1–2 standards / ownership / type safety | 0 | 0 | 5 | 8 |
| 3 error handling / security | 0 | 1 | 3 | 4 |
| 4a performance | 0 | 0 | 2 | 4 |
| 4c simplification | 0 | 0 | 3 | 7 |
| 5 test quality / coverage | 0 | 1 | 2 | 9 |
| **Total** | **0** | **2** | **15** | **32** |

49 findings, 0 BLOCKING. Every HIGH and MEDIUM is fixed in this PR, plus the cheap LOWs; the rest are
carried with a reason below. The two NOTE rows (#27, #33) are recorded but not counted as defects.
The rows consolidate the same-shape LOW nits — the review counts the repeated
`unwrap_or(Value::Null)` sites and the pre-existing test-quality items per site — so the 49 total
exceeds the row count.

## Findings and resolution

| # | Severity | Category | Where | Resolution |
|---|---|---|---|---|
| 1 | HIGH | batch recording first-action-only | `tests/functional/main.rs:590` `count_writes`, `tests/support/mod.rs:453` `RecordedRequest` | **FIXED**: `RecordedRequest` records every action `method`/`xpath` (`methods`, `xpaths`); `count_writes` and `count_method` scan the whole batch, so a write inside a multi-action envelope can no longer read as zero |
| 2 | HIGH | mock reply shape | `tests/support/mod.rs:761` `fixture_for` | **FIXED**: `reply_body`/`reply_action` build one reply per sent action keyed on that action's xpath, so a multi-action read keeps its per-xpath values and the reply length always matches the batch |
| 3 | MEDIUM | security / partial redaction | `commands.rs:1860` `redact_log_line` | **FIXED**: the scan walks every `key=value` token on the line — a second secret after an ordinary pair is redacted, and spaces around the `=` are kept |
| 4 | MEDIUM | security / file mode | `commands.rs:1879` `write_private_file` | **FIXED**: the mode is re-applied with `set_permissions(0o600)` after the open, so a pre-existing 0644 file is tightened; the create mode alone only covered new files |
| 5 | MEDIUM | blocking write on the runtime | `commands.rs:1815` `run_system_logs` save branch | **FIXED**: `write_private_file` runs in `tokio::task::spawn_blocking` |
| 6 | MEDIUM | untyped write failure | `commands.rs:1815` save branch | **FIXED**: an unwritable `--save` path is `CliError::Usage`, exit 2; the byte count is taken before the write |
| 7 | MEDIUM | clone-to-satisfy-borrowck | `commands.rs:1046` `run_host_show` | **FIXED**: the resolved host is taken by value, not cloned |
| 8 | MEDIUM | clone-to-satisfy-borrowck | `cli.rs:1065` `read_raw_value` | **FIXED**: `outcomes.pop()` owns the single outcome; the value is not cloned, and the length check is a match |
| 9 | MEDIUM | clone-to-satisfy-borrowck | `commands.rs:2085` `run_tree`, `2111` `summarize` | **FIXED**: the outcome is moved through the projection; keys are only cloned where the row owns them |
| 10 | MEDIUM | clone-to-satisfy-borrowck | `commands.rs:2169` `describe_row` | **FIXED**: `xpath`/`value` are moved out of the outcome instead of cloned |
| 11 | MEDIUM | clone-to-satisfy-borrowck | `commands.rs:2058` `multi_value` | **FIXED**: takes `outcomes` by value (`cli.rs` call site updated) |
| 12 | MEDIUM | clone-to-satisfy-borrowck | `commands.rs:218` `render_text` | **FIXED**: appends `'\n'` in place instead of rebuilding the string |
| 13 | MEDIUM | clone-to-satisfy-borrowck | `commands.rs:1826` `apply_tail` | **FIXED**: returns `Cow<str>`; the no-tail path borrows, the tail path owns one join |
| 14 | MEDIUM | swallowing serialization failure | `commands.rs:313` `run_hosts`, `1047` `run_host_show` `unwrap_or(Value::Null)` | **FIXED**: `to_json_value` maps a `serde_json` failure to `ApiError::Protocol`, so `--raw` never renders a successful `null` |
| 15 | MEDIUM | swallowing serialization failure | `commands.rs:311`, `1806` typed-accessor call sites | **FIXED**: the same `to_json_value` covers every `--raw` projection built from a typed model |
| 16 | MEDIUM | magic numbers | `commands.rs:750`, `754`, `2139` | **FIXED**: named `MAC_OCTETS`, `MAC_OCTET_DIGITS`, `MAX_IDS`, each citing its oracle line |
| 17 | MEDIUM | duplicated error mapping | `commands.rs:311`, `331`, `1806` `match client.X { Ok => Ok, Err => Err(self.fail(..)) }` | **FIXED**: `Session::{hosts, wan_status, logs}` hold the one mapping per read |
| 18 | LOW | unreachable arm | `commands.rs:2124` `summarize` | **FIXED**: the `other => other.clone()` arm cannot be reached; removed |
| 19 | LOW | redundant parameter | `commands.rs:2120`, `2129` `list_summary` | **FIXED**: the `first` parameter was re-derivable from the items; dropped |
| 20 | LOW | stale module doc | `commands.rs:3-13` module doc | **FIXED**: rewritten to name the read leaves plus the raw reads and self-introspection commands, and the decamelize/wire-key split |
| 21 | LOW | single-use helper | `commands.rs:2365` `catalog_unavailable` | **FIXED**: inlined at its one caller (`2379`) |
| 22 | LOW | single-use helper | `commands.rs:2265` `command_rows` | **FIXED**: inlined at its one caller (`2260`) |
| 23 | LOW | security / secret lifetime | `crates/sagemcom-api/src/auth.rs:107` password argument | **CARRY**: zeroizing the password needs a new crate (`zeroize`) — a dependency decision that needs the owner's permission, so it is not taken in this PR |
| 24 | LOW | missing-input-validation | `crates/sagemcom-api/src/action.rs:112` xpath | **CARRY**: an xpath reaches the wire percent-encoded inside the action object; it is argv-bounded and cannot inject an envelope field or a second action |
| 25 | LOW | missing connect timeout | `crates/sagemcom-api/src/transport.rs:136` | **CARRY**: pre-existing transport; the 15 s total timeout bounds every request, and a per-connection timeout is a transport-policy change for a later epic |
| 26 | LOW | missing read timeout | `crates/sagemcom-api/src/transport.rs:136` | **CARRY**: pre-existing; same bound and same owner decision as #25 |
| 27 | NOTE | doctest vs RS-21 | `crates/sagemcom-api/README.md` | **CARRY**: pre-existing; the RE5 sheet mandated the runnable doctest and RS-21 is a recorded project exception |
| 28 | LOW | hand-rolled `impl Transport` | `crates/sagemcom-cli/tests/support/mod.rs` | **CARRY**: pre-existing repo-wide test seam since RE0; replacing it is a project decision |
| 29 | LOW | test-module placement | `crates/sagemcom-cli/tests/*.rs` | **CARRY**: pre-existing flat layout that the nextest profiles select |
| 30 | LOW | test naming | new functional cases without the `test_` prefix | **CARRY**: pre-existing partial convention; the `test_` prefix is applied where the file already used it, and renaming the rest touches the `PARITY.md` citations |
| 31 | LOW | empty-identifier quirk | `commands.rs:1057` `resolve_host` | **CARRY**: an empty identifier resolves like the oracle's empty needle; behaviour is oracle parity and is documented in the command doc |
| 32 | LOW | public API surface | `crates/sagemcom-api/src/client.rs:1443` `decamelize_action_value` | **CARRY**: stays public — the CLI's raw reads call it on the value they receive |
| 33 | NOTE | fixture indirection | `tests/support/mod.rs:33` `include_str!` consts | **NO DEFECT**: the consts are the fixture registry; the path is compile-time checked and the manifest is verified by `scripts/fixtures-verify.sh` |
| 34 | LOW | blocking `std::fs` in async | `crates/sagemcom-cli/src/cache.rs:115` | **CARRY**: pre-existing cache reads on a cold path; the save path is fixed (#5), the cache read stays |

## Stage-2 re-validation

| Step | Status |
|---|---|
| `cargo fmt --all --check` | PASS |
| `cargo clippy --workspace --all-targets --locked -D warnings` | PASS |
| `RUSTDOCFLAGS="-D warnings" cargo doc` | PASS |
| `cargo nextest run -P unit` | PASS — 818 |
| `cargo nextest run -P functional` | PASS — 110 |
| `cargo test --doc --workspace --locked` | PASS — 1 |
| llvm-cov line / branch (unit+functional merged) | PASS — 98.01 % / 93.49 % |
| `gitleaks` / `cargo deny` / `cargo audit` / `cargo machete` / `cargo hack` | PASS |
| `./scripts/fixtures-verify.sh` | PASS — 49 fixtures |

## Final status

**PRODUCTION READY for the mocked surface — 2 HIGH and 15 MEDIUM fixed; the carried items are LOW or
pre-existing.** No BLOCKING finding. `paths` stays the named `PARITY.md` §7.2 exclusion (typed
`UnknownPath`, exit 4), and the live-modem acceptance remains operator-only and unexecuted (carried
`BLOCKING:`).

---

# Rust review — RE8 (topic/re8-cli-writes)

Date: 2026-12-08 · Branch: `topic/re8-cli-writes` · Project: `cargo-workspace`, async
Reviewers: standards+ownership (Phase 1–2), security (3), performance (4a), simplification (4c),
test-quality (5). Read-only review of `git diff main...HEAD` (the write half: the five §4.2 raw
writes, the 30 §4.3 group writes, the `--yes`/`--dry-run` gate and `system reboot`); fixes applied
afterwards in the same branch and re-reviewed in Stage 2.

## Totals

| Phase | critical | high | medium | low |
|---|---:|---:|---:|---:|
| 1–2 standards / ownership / type safety | 0 | 0 | 5 | 9 |
| 3 error handling / security | 1 | 2 | 3 | 6 |
| 4a performance | 0 | 0 | 3 | 6 |
| 4c simplification | 0 | 0 | 3 | 7 |
| 5 test quality / coverage | 0 | 3 | 2 | 4 |
| **Total** | **1** | **5** | **16** | **32** |

54 findings. One is **BLOCKING** and every BLOCKING, HIGH and MEDIUM finding is fixed in this PR,
each with its regression test in the gate; the 32 LOW findings are carried with a reason below. The
LOW rows consolidate same-shape nits, so the 32 LOW findings are recorded in 14 grouped rows (each
row states its count), and the 54 total exceeds the 36 rows.

## Findings and resolution

| # | Severity | Category | Where | Resolution |
|---|---|---|---|---|
| 1 | BLOCKING | security / credential leak | `commands.rs:2789` `write_gate` → `CliError::Confirmation` | **FIXED**: a confirmation envelope is an error path, so the output pipeline's redaction never ran on it and `system password` printed `OldPassword`/`NewPassword` in cleartext. `write_gate` now runs `output::redact(&write_action_values(actions)?)` before building the error (`commands.rs:2808`), so every key-suffixed secret is `"***"` at every depth; `commands/tests.rs:5459` asserts the redacted envelope, and `test_cli_system_password_without_yes_exits_six_and_sends_nothing` asserts the exit-6 zero-send path |
| 2 | HIGH | security / dry-run secret leak | `commands.rs:2823` `write_preview` | **FIXED**: a `setValue` carries its secret as `parameters.value` under an xpath that names it, which key-suffix redaction cannot see, so `wifi set --password` and `ddns set --password` previewed the new secret. `redact_xpath_secrets`/`is_secret_xpath` (`commands.rs:2830`, `:2857`) replace that value for a secret-suffixed xpath (`RD-10`); `test_cli_wifi_set_password_dry_run_redacts_the_key_passphrase` and `test_cli_ddns_set_password_dry_run_redacts_the_password` pin it, and `system reboot --dry-run` stays RT06-byte-exact because its xpath has no secret |
| 3 | HIGH | empty sentinel written as a target | `commands.rs:3297` `host_ipv4`, `:3286` `host_uid` | **FIXED**: a resolved host with no `IPAddress`/`uid` sent `InternalClient: null` or an empty address, so `dmz set`, `portfw add`, `wifi`/`dhcp unreserve` could write to a null target. Both accessors now return `ApiError::Protocol` (exit 4); `test_cli_portfw_add_host_without_ipv4_exits_four_and_sends_no_add` and `test_cli_dmz_set_host_without_ipv4_exits_four_and_sends_no_write` assert the exit, the message and zero writes |
| 4 | HIGH | missing in-gate proof | `tests/functional/main.rs:5830` | **FIXED**: `system reboot --yes` had a dry-run test and an exit-6 test but no mocked send. `test_cli_system_reboot_with_yes_sends_one_reboot_action` asserts exactly one recorded POST carrying exactly one `reboot` action with `parameters.source = "GUI"`; no socket, no live send |
| 5 | HIGH | vacuous enumeration | `tests/functional/main.rs:6109` | **FIXED**: the write-leaf table asserted only its own length, so it could name a leaf the `clap` tree does not register. `test_cli_write_leaf_suite_names_every_registered_write_leaf` anchors `WRITE_LEAVES` against `sagemcom commands` (the registered tree), then asserts no leaf is missing, no leaf repeats and every test name carries the `test_` prefix |
| 6 | HIGH | xpath-only assertion | `tests/functional/main.rs:4698`, `:4726`, `:4159` | **FIXED**: `upnp on/off` and `dhcp set` asserted the sent xpaths but not the written value, so a `true`/`false` or pool-value inversion would pass. Both `parameters/value` members are now asserted for `upnp on`/`upnp off`, and `test_cli_dhcp_set_sends_the_pool_changes` asserts each pool value |
| 7 | MEDIUM | string-typed gate shape | `commands.rs:2707` `WriteKind` | **FIXED**: the confirmation shape was selected by comparing the `what` string, so a label change silently changed the envelope. `WriteKind::{Batch, Delete, Other}` now selects it (`commands.rs:2718` `WriteGate::kind`) |
| 8 | MEDIUM | always-present action list | `CliError::Confirmation.actions` | **FIXED**: the variant carried a `Value` for every write, so `batch` had to carry a list the oracle omits (`cli.py:460`). `actions` is now `Option<Value>`; `None` is the batch shape and every single-leaf gate carries `Some(redacted)` |
| 9 | MEDIUM | duplicated gate constructors | `commands.rs:2735` `WriteGate` | **FIXED**: `batch`, `delete` and `confirm_always` repeated the whole struct literal. Each now uses `..Self::from_context(context, …)`, so the flag wiring exists once |
| 10 | MEDIUM | duplicated destructive set | `commands.rs:2785` `is_destructive` | **FIXED**: `deleteChild`/`reboot`/`reinitialize` was enumerated at more than one gate. One `pub(crate) fn is_destructive` serves `rpc`, `batch` and the `system` writes (`DESIGN.md` §12.4) |
| 11 | MEDIUM | implicit always-confirm rule | `commands.rs:2730` `requires_confirmation` | **FIXED**: `system password` gates although `changeClearPassword` is not in the destructive method set, and that rule was implied by the label. It is now an explicit field with the `cli.py:1643-1664` citation, so a future leaf cannot inherit it by naming |
| 12 | MEDIUM | shallow envelope redaction | `commands.rs:2808` | **FIXED**: redacting only the top-level `parameters` left a nested secret in cleartext. The gate reuses `output::redact`, whose walk covers every depth of the action array |
| 13 | MEDIUM | missing leak assertion | `commands/tests.rs:5459` | **FIXED**: the write-gate tests asserted only `is_err()`. They now assert the redacted `parameters` object and that the cleartext `old-pass`/`new-pass` strings are absent from the envelope |
| 14 | MEDIUM | wasted lowercase allocation | `commands.rs:2857` `is_secret_xpath` | **FIXED**: the xpath was lowercased before the method was checked. `redact_xpath_secrets` now filters on `method == "setValue"` first, so a `getValue`/`addChild` action never allocates a lowercased xpath |
| 15 | MEDIUM | eager error message | `commands.rs:2773` `WriteGate::message` | **FIXED**: the confirmation message was built for every write. It is now built only on the destructive-without-`--yes` path |
| 16 | MEDIUM | double serialization | `commands.rs:2823` `write_preview` | **FIXED**: the action list was serialized for the preview and again for the rendered value. One `serde_json::to_value` result is mutated in place by `redact_xpath_secrets` and rendered once |
| 17 | MEDIUM | uncited write helpers | `commands.rs:2789-2868` | **FIXED**: the gate, the preview and the redaction carry doc comments that name the oracle ranges they port (`cli.py:129-140`, `:131-133`) and state why the hardening exists, so the divergence is readable at the call site |
| 18 | MEDIUM | inline wire-method projection | `commands.rs:2871` `action_method` | **FIXED**: the method match lived inside the destructive predicate. `action_method` is the one projection, and `is_destructive` reads it |
| 19 | MEDIUM | stale write-path comments | `commands.rs` write section | **FIXED**: three comments described the preview as a raw dump of the actions; they now name the two redaction paths (key-suffix and xpath-suffix) and why both are needed |
| 20 | MEDIUM | weak gate tests | `commands/tests.rs` write-gate cases | **FIXED**: the cases now assert the envelope payload, the message text and the gate kind, not just that an error came back |
| 21 | MEDIUM | duplicate-leaf hole | `tests/functional/main.rs:6109` | **FIXED**: a repeated table entry would have padded the count. `leaves.sort_unstable(); dedup()` plus a sorted-set equality assert makes a duplicate fail |
| 22 | MEDIUM | stale status counts | `docs/PROJECTPLAN.md` §3 RE8.P1/P2/P3, `08-RE8-cli-writes.md` §11 | **FIXED**: the three status lines and the sheet still carried the RE7-era unit/functional counts. They now record `999 unit / 230 functional / 1 doc test; 71 fixtures`, re-measured with `cargo nextest list -P unit`/`-P functional` |
| 23 | LOW (1) | security / secret lifetime | `crates/sagemcom-api/src/auth.rs` password argument | **CARRY**: zeroizing the password needs a new crate (`zeroize`) — a dependency decision that needs the owner's permission, so it is not taken in this PR |
| 24 | LOW (2) | missing transport bounds | `crates/sagemcom-api/src/transport.rs` connect/read timeout | **CARRY**: pre-existing; the 15 s total timeout bounds every request, and per-connection timeouts are a transport-policy change for a later epic |
| 25 | LOW (4) | flattened option sets | `GlobalArgs`, `RunContext`, `WriteGate` visibility | **CARRY**: the flat flag sets and the `pub(crate)` `WriteKind`/`is_destructive` are wider than their call sites. A nested options struct plus narrower visibility is a cross-cutting signature change with no behaviour gain, so it waits for a quiet branch |
| 26 | LOW (3) | output pipeline clones | `output.rs::emit` stage chain | **CARRY**: each stage clones once per row and the `Cow` redesign is still open from RE6; the write path renders one preview row, so the cost is cold and bounded |
| 27 | LOW (2) | file size | `commands.rs` (4,482 lines; the write section opens at `:2700`) | **CARRY**: the ~1.8 k-line write half is separable into `commands/write.rs`, but a module split inside an acceptance PR widens the diff without changing a contract |
| 28 | LOW (4) | test infrastructure | `tests/support/mod.rs` hand-rolled `impl Transport`, `tests/functional/main.rs` flat layout, `test_` naming | **CARRY**: pre-existing repo-wide seams since RE0; replacing the transport double or the flat layout is a project decision, and the names are `PARITY.md` citations |
| 29 | LOW (1) | doctest vs RS-21 | `crates/sagemcom-api/README.md` | **CARRY (DELIBERATE)**: pre-existing; the RE5 sheet mandated the runnable doctest and RS-21 is a recorded project exception |
| 30 | LOW (2) | duplicated secret-suffix lists | `commands.rs::is_secret_xpath` vs `output.rs::is_secret_key` | **CARRY**: one rule matches a key, the other an xpath tail, and each is pinned by its own test. Merging them needs a mode flag and would blur the `RD-10` contract |
| 31 | LOW (2) | table name duplication | `tests/functional/main.rs` `WriteLeaf::test_name` | **CARRY**: Rust has no reflection, so the table needs the test's name as a string beside the fn pointer; the `test_` prefix and the dedup asserts keep it honest |
| 32 | LOW (1) | over-narrow error kind | `commands.rs:2865` `write_action_values` | **CARRY**: a `serde_json` failure maps to `CliError::Usage`; an `Action` serializes infallibly, so the arm is unreachable in practice and stays typed rather than growing a variant |
| 33 | LOW (3) | repeated status sentence | `docs/PROJECTPLAN.md` §3 RE8.P1/P2/P3 | **DELIBERATE**: each sub-phase carries its own status line, so the shared tail sentence repeats three times; a shared pointer would break the per-phase read |
| 34 | LOW (1) | per-leaf gate labels | `commands.rs` ~40 `WriteGate::from_context(context, "…")` sites | **DELIBERATE**: the label is the confirmation message text and each cites its oracle line; a table indirection would hide the per-leaf contract the tests assert |
| 35 | LOW (2) | redaction scope nits | `commands.rs:2830` `redact_xpath_secrets` | **DELIBERATE**: the walk covers the top-level action array because that is the only shape a write builds, and it lowercases one xpath per `setValue`; both are bounded by the batch size (≤ 90) |
| 36 | LOW (4) | misc type nits | `WriteKind` derives, silent non-array return, `requires_confirmation` `bool` | **DELIBERATE**: the `PartialEq` derive backs one comparison, the non-array arm is a no-op guard that keeps the helper total, and the `bool` mirrors the oracle's `yes=yes` parameter |

## Stage-2 re-validation

| Step | Status |
|---|---|
| `cargo fmt --all --check` | PASS |
| `cargo clippy --workspace --all-targets --locked -D warnings` | PASS |
| `RUSTDOCFLAGS="-D warnings" cargo doc` | PASS |
| `cargo nextest run -P unit` | PASS — 999 |
| `cargo nextest run -P functional` | PASS — 230 |
| `cargo test --doc --workspace --locked` | PASS — 1 |
| llvm-cov line / branch (unit+functional merged, `sagemcom-cli`) | PASS — 97.92 % / 94.29 % |
| `gitleaks` / `cargo deny` / `cargo audit` / `cargo machete` / `cargo hack` | PASS |
| `./scripts/fixtures-verify.sh` | PASS — 71 fixtures |

## Final status

**PRODUCTION READY for the mocked surface — live reboot deferred until all epics complete and the
operator is onsite.** The one BLOCKING finding (the confirmation-envelope credential leak) and all
five HIGH findings are fixed; the 32 LOW findings are carried or recorded as deliberate, with the
reason in their row. `system reboot` and `rpc … reboot` stay mocked-only; the live-reboot `BLOCKING:`
in `PARITY.md` §7.3 stands until the operator records the transcript.

---

# Rust review — RE10 (topic/re10-daemon-ladder-inputs)

Date: 2026-12-08 · Branch: `topic/re10-daemon-ladder-inputs` · Project: `cargo-workspace`, async
Reviewers: standards+ownership (Phase 1–2), security (3), performance (4a), simplification (4c),
test-quality (5). Read-only review of `git diff main...HEAD` (the daemon input half: `config.rs`,
`probes.rs`, `ladder.rs`, `cli.rs` with the startup prelude, the parity row tables and the probe
integration suite); fixes applied afterwards in the same branch (`488181b`) and re-reviewed in
Stage 2. No loop, no control plane and no actuator exist in the diff, so none was reviewed.

## Totals

| Phase | critical | high | medium | low |
|---|---:|---:|---:|---:|
| 1–2 standards / ownership / type safety | 0 | 0 | 7 | 13 |
| 3 error handling / security | 0 | 1 | 6 | 8 |
| 4a performance | 0 | 0 | 3 | 6 |
| 4c simplification | 0 | 0 | 5 | 9 |
| 5 test quality / coverage | 0 | 0 | 4 | 9 |
| **Total** | **0** | **1** | **25** | **45** |

71 findings, 0 BLOCKING. The one HIGH and all 25 MEDIUM findings are fixed in this PR; the 45 LOW
findings are carried with a reason below. Rows that consolidate same-shape findings state a count —
one MEDIUM row records two missing tests, and the LOW rows group their nits — so the 71 total exceeds
the 37 rows. The rows are grouped for reading, not by phase.

## Findings and resolution

| # | Severity | Category | Where | Resolution |
|---|---|---|---|---|
| 1 | HIGH | probe-client failure counted as all sites down | `crates/sagemcom-daemon/src/probes.rs:234` `sites_ok`, `:276` `probe_client` | **FIXED**: a failed `Client::build` returned `false` from `sites_ok`, and `LadderInput::sites` is a `bool`, so a client problem was indistinguishable from "every site down" and was the value the ladder would count. `sites_ok` now returns `Result<bool, ProbeError>`, a build failure is `ProbeError::Client`, and the caller cannot reach the failure counter because of a client problem |
| 2 | MEDIUM | memoized failure | `probes.rs:276` `probe_client` | **FIXED**: `OnceLock<Option<Client>>` memoized a failed build for the process lifetime, so one transient failure made every later cycle all-sites-down. Only a successful build is stored (`OnceLock<Client>`); a failure is returned and retried on the next cycle |
| 3 | MEDIUM | task death folded into a site result | `probes.rs:243` join loop | **FIXED**: `joined.is_ok_and(…)` treated `Err(JoinError)` as an ordinary failed site. The loop now has split `Ok(true)` / `Ok(false)` / `Err(_)` arms, and the `Err` arm states that a panicked or aborted probe task is not a site verdict |
| 4 | MEDIUM | hand-rolled URL validation | `config.rs:472` `is_probe_url` | **FIXED**: `strip_prefix("https://")` plus a `split(['/', '?', '#'])` authority check accepted targets the client cannot send and re-implemented a parser. Validation now uses `reqwest::Url::parse` and requires the `http`/`https` scheme and a non-empty host |
| 5 | MEDIUM | unbounded site list | `config.rs:397` `ProbesSection::validate` | **FIXED**: nothing bounded the list, so a configuration could spawn one probe task per entry. `MAX_SITES = 16` rejects a longer list and `DESIGN.md` §10.1 records the cap |
| 6 | MEDIUM | unbounded site URL | `config.rs:403` | **FIXED**: `MAX_SITE_URL_LEN = 2_048` rejects an over-long URL before it reaches the client |
| 7 | MEDIUM | cheap checks after the parse | `config.rs:393-416` | **FIXED**: the count and length checks now run before `is_probe_url`, so an over-full or over-long list is rejected without parsing every URL |
| 8 | MEDIUM | default socket under a world-writable parent | `config.rs:295` `linux_fallback_socket_path` | **FIXED**: Linux without `XDG_RUNTIME_DIR` defaulted to `/tmp/sagemcom-daemon.sock`, whose parent `validate_socket_path` rejects (mode 0777), so the shipped default failed its own validation. The fallback is `$HOME/.local/state/sagemcom/daemon.sock` (parent created 0700); `/tmp` is reached only when `HOME` is unset too, and the runbook then tells the operator to set `control.socket_path` |
| 9 | MEDIUM | env-file mode unchecked | `config.rs:605` `require_private_env_file` | **FIXED**: `load_secret` read the `.env` without checking its mode, so a 0644 password file was accepted. Group or other bits now raise `SecretError::LooseEnvFile` with a `chmod 600` message — exit 3 — before the file is read |
| 10 | MEDIUM | duplicated env parser | `config.rs:568` `load_secret` | **FIXED**: the hand-rolled `parse_env`/`unquote` pair diverged from the shared `dotenvy` parser the CLI uses. It is deleted; `dotenvy::from_read_iter` parses the file and `dotenvy` is a workspace dependency |
| 11 | MEDIUM | bool return hid a probe failure | `probes.rs:234` | **FIXED**: `sites_ok` returning `bool` made "the client did not build" and "no site answered" the same value at the type level. The `Result<bool, ProbeError>` return makes the distinction unrepresentable |
| 12 | MEDIUM | tautological row count | `tests.rs:143`, `:155`, `:167` | **FIXED**: each check compared `CONFIG_ROWS.len()`/`LADDER_ROWS.len()` (or their sum) with the literal the array length already fixes, so it could not fail. The length asserts are removed; the declared-test check is the assertion |
| 13 | MEDIUM | const assertion tests nothing | `tests.rs` (deleted `test_daemon_package_is_named_for_the_binary`) | **FIXED**: it compared `env!("CARGO_PKG_NAME")` with the same literal the manifest declares. Removed |
| 14 | MEDIUM | missing `publish = false` | `crates/sagemcom-daemon/Cargo.toml:8` | **FIXED**: the new workspace member could be published under the crate name. `publish = false` now matches the other logic crates |
| 15 | MEDIUM | no TCP timeout proof | `crates/sagemcom-daemon/tests/probes/main.rs:125` | **FIXED (claim narrowed in RE11 Phase 0)**: the suite proved only a closed port. The shipped test is `test_tcp_reachable_unroutable_returns_false_without_panic`; it dials TEST-NET-1 (`192.0.2.1:9`) and asserts `false` and no panic inside a 2 s bound. It proves the failed-connect path, not the timeout arm (a SYN to TEST-NET-1 may time out or fail unreachable); the `tokio::time::timeout` wrapper is proven by `test_sites_ok_silent_server_request_timeout_returns_false` instead. The row's acceptance wording and `PARITY.md` §6.2 were narrowed to match |
| 16 | MEDIUM | no site-request timeout proof | `tests/probes/main.rs:206` | **FIXED**: `test_sites_ok_silent_server_request_timeout_returns_false` uses a loopback server that accepts and never answers, so the per-request timeout arm is asserted with an elapsed bound |
| 17 | MEDIUM | real adapter untested | `probes/tests.rs:346` | **FIXED**: every link test drove `select_link`/`link_up` with records; the one real `if_addrs` adapter had no test. `test_local_link_adapter_with_unknown_interface_returns_down` runs `local_link` on the host and asserts `Down` |
| 18 | MEDIUM | loose env untested at the CLI | `cli/tests.rs:328` | **FIXED**: `test_cli_startup_loose_env_file_exits_three` writes a 0644 `.env` and asserts exit 3 plus the `chmod 600` message |
| 19 | MEDIUM | env test masked the new rule | `cli/tests.rs:304` `test_cli_startup_reads_env_file` | **FIXED**: the accepted-path test wrote its `.env` with the default 0644 mode, which the new check rejects. It now sets 0600, so it keeps proving the accepted path rather than the rejection |
| 20 | MEDIUM (2) | socket fallback untested | `config/tests.rs:1044` | **FIXED**: `test_config_default_socket_path_linux_without_xdg_validates` proves the `$HOME/.local/state` path and runs `validate_socket_path` over it; `test_config_default_socket_path_linux_without_xdg_or_home` proves the `/tmp` value only when `HOME` is absent. Neither branch of the new fallback had a test |
| 21 | MEDIUM | site caps untested | `config/tests.rs:599` | **FIXED**: `test_config_sites_cap_accepts_sixteen`, `test_config_sites_cap_rejects_too_many` and `test_config_sites_length_rejects_too_long` pin both boundaries |
| 22 | MEDIUM | stale DESIGN config table | `docs/DESIGN.md` §10.1 | **FIXED**: the `probes.sites` row now states non-empty, at most 16, absolute `http`/`https` with a host, at most 2048 characters |
| 23 | MEDIUM | stale DESIGN password rule | `docs/DESIGN.md` §10.1 | **FIXED**: the paragraph now says a loose env file is rejected with a `chmod 600` message and that a loose `.env` exits 3 |
| 24 | MEDIUM | stale runbook socket row | `docs/runbooks/daemon-install.md` | **FIXED**: the default-socket row and the `$XDG_RUNTIME_DIR`-unset troubleshooting row now name `~/.local/state/sagemcom/daemon.sock` (parent 0700) |
| 25 | MEDIUM | stale client doc | `probes.rs:268-284` | **FIXED**: the `probe_client` doc said a build failure "makes the step fail", which described the counting bug. It now states the successful-build-only memoization and the separate error contract |
| 26 | LOW (6) | config typing | `config.rs:96-121` `DaemonSection`/`ModemSection` | **CARRY**: the six numeric fields (`interval_secs`, `probe_timeout_secs`, `failure_threshold`, `reboot_cooldown_secs`, `max_reboots_per_run`, `port`) are bare `i64` with `validate()`, so a default-constructed value can be invalid by type. Newtypes with fallible constructors touch the serde surface and every accessor, so the conversion is carried until the daemon config has its RE11/RE12 fields |
| 27 | LOW (10) | public API surface | `config.rs`, `probes.rs`, `ladder.rs` public types | **CARRY**: `DaemonConfig`, the four sections, `LoadedConfig`, `ConfigError`, `SecretError`, `ProbeError` and `LadderOutcome` lack `#[non_exhaustive]`, so a variant or field addition is breaking. The crates are `publish = false` workspace members with no external consumer, so the attribute waits for a release decision |
| 28 | LOW (2) | hand-rolled flag set | `probes.rs:38` `InterfaceFlags` | **CARRY**: the two-flag bit-set (`contains`/`union`) re-implements what `bitflags` or two `bool`s give. It is a dozen lines, backs one predicate and is pinned by the link tests; a dependency is not worth the swap |
| 29 | LOW (1) | single-use wrapper | `ladder.rs:70` `sites_decision` | **CARRY**: the helper wraps a two-arm `if` used once. Inlining it would put the site rule inside a `match` arm and lose its name; the `§10.2` citation reads better on the helper |
| 30 | LOW (2) | row-table substring weakness | `tests.rs:127` `declares` | **CARRY**: `source.contains("fn name(")` also matches a commented-out or differently scoped declaration, so a deleted test could still satisfy the table. A real fix needs a parser or `syn`; the tables are checked in review and the names are `PARITY.md` citations |
| 31 | LOW (1) | proof not in this gate | `crates/sagemcom-daemon/src/kani.rs` | **CARRY**: Kani is not run here; the §15.2 rule keeps it in the nightly job, and the harness lands nightly-only until the RE15 toolchain decision |
| 32 | LOW (17) | unverified parity rows | `docs/PARITY.md` §6.3-§6.5 | **CARRY**: the 5 policy rows and the 12 control-plane rows are `unverified`; the policy needs the reboot actuator, the control rows need the UDS server. Both are RE11/RE12 and are recorded as such in the plan |
| 33 | LOW (2) | file size | `config.rs` 777 lines, `config/tests.rs` 1,506 lines | **CARRY**: the config module and its table-heavy test module are separable, but a module split inside an acceptance PR widens the diff without changing a contract |
| 34 | LOW (1) | test infrastructure | `crates/sagemcom-daemon/tests/probes/main.rs` | **CARRY**: the loopback HTTP/TCP servers are hand-rolled rather than a small shared support crate; they match the repo's existing test seam and are confined to one file, so the shared crate waits for a second consumer |
| 35 | LOW (1) | secret lifetime | `config.rs:551` `load_secret` | **CARRY**: the password is wrapped in `SecretString`, but the environment value and the file text pass through `String` before the wrap and cannot be zeroized. That needs `zeroize` on those paths — the same dependency decision carried since RE4 |
| 36 | LOW (1) | writer trio | `cli.rs:47` `RunContext` | **CARRY**: three `&mut dyn Write` fields instead of one sink. It is the test seam that lets each stream be asserted separately, and the daemon has no logger yet |
| 37 | LOW (1) | I/O inside validation | `config.rs:351` `DaemonConfig::validate`, `:466` `interface_exists`, `:490` `validate_socket_path` | **CARRY**: validation enumerates interfaces and stats the socket parent, so it is not pure. The rules are inherently host-dependent (an interface must exist; the parent must be private), and the functions are split so the pure field checks stay separately testable |

## Stage-2 re-validation

| Step | Status |
|---|---|
| `cargo fmt --all --check` | PASS |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | PASS |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | PASS |
| `cargo nextest run -P unit` | PASS — 1152 |
| `cargo nextest run -P functional` | PASS — 260 |
| `cargo test --doc --workspace --locked` | PASS — 1 |
| llvm-cov line / branch (unit+functional merged, `--ignore-filename-regex 'src/main\.rs$'`) | PASS — 97.81 % / 94.23 % |
| `gitleaks` / `cargo deny` / `cargo machete` / `cargo hack` | PASS |
| `cargo audit` | NOT RUN — the local advisory-db clone is incomplete and cannot be refreshed from this host; `cargo deny check advisories` passed over the same advisory set |
| `./scripts/fixtures-verify.sh` | PASS — 90 fixtures |

## Final status

**PRODUCTION READY for the mocked surface — no daemon loop, no actuator, no reboot call; live reboot
deferred until all epics complete and the operator is onsite.** The one HIGH finding (a probe-client
build failure counted as an all-sites-down result) and all 25 MEDIUM findings are fixed; the 45 LOW
findings are carried with the reason in their row. The delivered boundary is `init` plus the startup
prelude — config path, validation, secret — and the pure `decide` function; the startup prelude still
prints that the monitor loop is not implemented, and no test or code path can reboot the modem.

# Rust review — RE11 (topic/re11-daemon-runtime-policy)

Date: 2026-12-09 · Branch: `topic/re11-daemon-runtime-policy` · Project: `cargo-workspace`, async
Reviewers: standards+ownership, security (reboot boundary), performance/async, simplification,
test-quality. Read-only review of `git diff main...HEAD`, then a fix pass on the same branch.

## Totals

| Lens | critical | high | medium | low |
|---|---:|---:|---:|---:|
| Standards / ownership | 1 | 1 | 2 | 9 |
| Security / reboot boundary | 1 | 1 | 3 | 2 |
| Performance / async | 0 | 1 | 4 | 3 |
| Simplification | 0 | 0 | 5 | 7 |
| Test quality | 0 | 3 | 4 | 6 |

The same defect was often found by two lenses (the failed-reboot retry and the dead cycle lock).
After de-duplication: **2 critical, 4 high, 15 medium, 24 low**; the criticals and every high and
medium are fixed in this PR; the lows are fixed where cheap and carried with a reason below.

## Fixes applied

| Severity | Where | Defect | Resolution |
|---|---|---|---|
| critical | `tests/operator/main.rs:24` | `.expect()` in a helper fails `clippy::expect_used = "deny"`; the gate could not pass | helper returns `io::Result`, tests use `?` |
| critical | `daemon.rs::maybe_reboot` | a failed `reboot()` left the counter at the threshold with no cooldown, so the next failing cycle re-sent it (post-send I/O error → double reboot, cap never counted it) | `record_reboot` runs **before** the call; the cooldown/window entry stands even on error; two-cycle test proves one call |
| high | `daemon.rs::wan_outcome` | `UnknownPath` counted as a transport failure, contradicting rule 4 | maps to `WanOutcome::Unknown`; mapping and cycle tests added |
| high | `daemon.rs` startup/relogin | the two `login()` awaits were outside any `select!`, ignoring signals for up to the API timeout and overrunning the 8 s shutdown | both raced against `shutdown.changed()`; paused-time tests added |
| high | `daemon.rs::run` | the binary had no agent refusal, so an agent could start the live daemon and reach a reboot | refuses `AGENT=1` unless `SAGEMCOM_ALLOW_AGENT=1`; two env-injected tests; runbook notes |
| medium | `probes.rs::sites_ok` | a `JoinError` was swallowed; when every task died the function returned `Ok(false)` ("all sites down") | join errors logged; `ProbeError::Task` when no task returned a result; cycle counts nothing; aborted-set test |
| medium | `daemon.rs` cycle lock | a local `Mutex<()>` whose `try_lock` could never fail — dead code claiming the no-overlap guarantee | mutex removed; the inline await + `MissedTickBehavior::Delay` is the coalescer; DESIGN §3.4/§10.2, PARITY §6.2, the sheet and PROJECTPLAN updated; RE12 owns the shared lock |
| medium | `daemon.rs::policy_config` | an out-of-range positive `failure_threshold` became `1` (reboot after one failure) | `unwrap_or(u32::MAX)`; cooldown overflow falls back to 24 h |
| medium | `policy.rs` / `kani.rs` | `decide_secs` duplicated `decide`'s branch order, and the totality harness asserted a tautology | shared `decide_from`; Kani asserts no-reboot-at-cap/cooldown and reboot-implies-threshold |
| medium | `policy.rs::record_failure` | unused `_cfg` parameter forced every caller to pass state it ignored | parameter removed |
| medium | `scripts/operator/daemon-acceptance.sh` | `daemon check-now` can itself trigger a reboot, so "ONE reboot" could issue two; `AGENT=1` blocked `--help`/`--dry-run` | `check-now` removed; agent refusal moved into the live guard; `CI=1` and `AGENT=1 --help` tests added |
| medium | `policy/tests.rs`, `daemon/tests.rs` | non-discriminating tests: cap-prune never pruned, relogin no-count passed at the default threshold, no modem short-circuit call-count test, weak totality assertions | tests rewritten: real prune, threshold-1 relogin, `wan_calls == 0 && site_calls == 0`, per-case decisions |
| medium | `PARITY.md` §6.2 WAN row | cited only the pure ladder tests, not the new client call/mapping | added `test_wan_step_*` and the two cycle mapping tests |
| medium | `src/tests.rs` | the named-test parity guard covered §6.1/§6.2 only | `POLICY_ROWS` added for the three promoted §6.3 rows |
| low | `client.rs`, `daemon.rs`, `tests/daemon/main.rs` | missing `# Errors` on `ModemClient`; unnecessary `Box::pin`; stale `sites` doc; unused public `BoxFuture` re-export | all fixed |

## Carried LOWs (with reason)

| Where | Finding | Reason |
|---|---|---|
| `daemon.rs::client_config` | the password is copied into `ClientConfig.password`, a plain `String` that is not zeroized | the API crate's public type is `String`; zeroization is the carried dependency decision (#35) and would change `sagemcom-api` |
| test names | `daemon_cooldown`, `policy_threshold_reboot` etc. omit the RS-9 `test_` prefix | the names are fixed by `DESIGN.md` §15.4 and cited verbatim in `PARITY.md`; renaming would break the row citations |
| `probes/tests.rs` | the real `Probes` tests bind a loopback listener and enumerate interfaces in the unit profile | the same pattern landed in RE10 and the `-P unit` rows cite those names; CI runs them on loopback only |
| `daemon.rs::modem_port`/`tick_interval` | a directly built `Daemon` with an invalid config gets clamped values | `Daemon::new` is crate-public for tests; the production path validates first. Newtypes are the carried #26 decision |
| `daemon.rs::run_cycle` | `LadderOutcome::Skip` is unreachable because the link gate returns first | kept for exhaustiveness; `decide` is the single source of the skip rule and its unit tests cover it |
| `daemon.rs::shutdown_client` | the 8 s outer timeout cannot fire while logout is capped at 2 s | belt-and-braces per `DESIGN.md` §10.7; RE12's expanded shutdown will exercise it |
| `cli.rs::run` | the `None` arm is unreachable from `main` | the function is the testable command dispatcher; removing the arm would split `init` dispatch across files |
| `daemon.rs::relogin` | the login-failure counter lives in `run_loop` while the policy lives in `Cycle` | two owners, both private to the loop; moving it is cosmetic |

## Safety statement

No test and no command in this PR run reboots the modem. Every `reboot` call site is the
`ModemClient` seam, every test reaches it through the recording fake, and the cycle suite asserts
call counts only. The operator script was executed only in its `--help`, `--dry-run`, `AGENT=1` and
`CI=1` refusal paths; live mode was never run. The live daemon acceptance stays deferred until every
epic is complete and the operator is onsite.

## Stage-2 re-validation

| Step | Status |
|---|---|
| `cargo fmt --all --check` | PASS |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | PASS |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | PASS |
| `cargo nextest run -P unit` | PASS — 1225 |
| `cargo nextest run -P functional` | PASS — 272 |
| llvm-cov line / branch (unit+functional merged, `src/main\.rs$` excluded) | PASS — 97.19 % / 94.21 % (864 branches) |
| `cargo deny` / `cargo audit --db` / `cargo machete` / `cargo hack` | PASS |
| `gitleaks git --all` | PASS (the fake test password is marked `gitleaks:allow` and fingerprinted in `.gitleaksignore`) |
| `./scripts/fixtures-verify.sh` | PASS — 90 fixtures |

# Rust review — RE12 (topic/re12-control-plane)

Date: 2026-12-09 · Branch: `topic/re12-control-plane` · Project: `cargo-workspace`, async
Reviewers: standards+ownership, security (reboot/socket boundary), performance/async,
simplification, test-quality. Read-only review of `git diff main...HEAD`, then a fix pass on the
branch.

## Totals

| Lens | critical | high | medium | low |
|---|---:|---:|---:|---:|
| Standards / ownership | 0 | 2 | 5 | 10 |
| Security / reboot boundary | 1 | 0 | 0 | 4 |
| Performance / async | 0 | 0 | 1 | 4 |
| Simplification | 0 | 0 | 7 | 5 |
| Test quality | 0 | 5 | 6 | 4 |

After de-duplication: **1 critical, 4 high, 15 medium, 22 low**. The critical and every high and
medium are fixed in this PR; the lows are fixed where cheap and carried with a reason below.

## Fixes applied

| Severity | Where | Defect | Resolution |
|---|---|---|---|
| critical | `control.rs::post_check` → `state.rs::run_steps` | `POST /v1/check` ran the scheduled cycle and could actuate a real reboot, so a stray `curl` could reboot without `confirm` | `CycleOrigin { Scheduled, Manual }`; a manual check records failures but never actuates; the scheduled loop decides. Tests: `control_check_manual_does_not_reboot`, `control_check_next_cycle_reboots_after_manual_threshold`; DESIGN §11.2 records it |
| high | `state.rs` lock helpers | `PoisonError::into_inner` served half-applied state, against the standard | one `lock`/`read`/`write` helper with `#[expect(clippy::expect_used, reason = "a poisoned lock is a bug")]`; a poison aborts |
| high | `daemon.rs::next_deadline` | `Instant + interval` could panic for a huge live-settable `interval_secs` | config validates `1..=86_400`; `checked_add` with an 86 400 s clamp |
| high | `config.rs::validate_socket_path` | an over-long `control.socket_path` passed validation and PUT, then exited 2 at the next start | the 103/107-byte ceiling moved into `config` and is rejected with a 400 naming the field |
| high | `control.rs::put_config` | concurrent PUTs could lose an update and leave memory/file divergent | `Shared::config_lock` held across read → merge/validate/persist → swap |
| high | tests | `/v1/check` reboot accounting, the loop's lock-skip arm, the production bind/unlink glue, per-field patch merges and the §6.4 parity guard were untested | added `control_check_manual_does_not_reboot`, `daemon_cycle_lock_skips_a_tick`, `test_daemon_control_bind_conflict_exits_usage`, `test_config_patch_each_field_moves_only_itself`, `CONTROL_ROWS`, atomic-inode, 502 wire and PUT-then-GET tests |
| medium | `state.rs` | `owner_uid` used `Relaxed` | `SeqCst` |
| medium | `control.rs`/`daemon.rs` | `let _ = shutdown.send(...)` and `let _ = write!` discarded results | `Shared::request_shutdown()` logs `SendError`; the string write uses an `expect` with a reason |
| medium | `daemon.rs` | a shutdown set before `subscribe()` was missed | `shutdown_request` checks `borrow_and_update()` before awaiting, in the startup select and the loop |
| medium | `control.rs::finish_bind` / stale unlink | `set_permissions`/`metadata` followed symlinks; the stale unlink was not re-checked | `symlink_metadata` + `is_socket` before chmod/capture; the stale unlink re-stats and only removes a socket; `tokio_listener` takes the std listener so no handle keeps LISTEN during the drain |
| medium | `control.rs::post_check` | a `relogin` abort was reported as a modem/WAN failure | distinct message for the session case |
| medium | `control.rs::put_config` | fsync ran on a runtime worker | merge/validate/persist moved into `spawn_blocking` |
| medium | `control.rs`/`state.rs` | duplicate `control::run` lifecycle; the shipped `run_with_control_plane` was untested | `control::run` deleted; the production glue has a test |
| medium | `config.rs::persist` | a PUT after a defaults start failed when the config parent was absent | the parent is created 0700 (`test_config_put_creates_a_missing_parent_directory`) |
| medium | `config.rs` tests | the atomicity test could not fail on a non-atomic write | inode-change and failed-persist-keeps-the-old-file tests |
| medium | `PARITY.md` | stale target symbols (`daemon.rs::maybe_reboot`, `control.rs::{check,reboot,stop}`) | updated to the shipped names |
| low | `Shared` | `client()`/`policy()` handed out an unguarded reboot path publicly | narrowed to `pub(crate)`; `Status` no longer derives `Serialize` |

## Carried LOWs (with reason)

| Where | Finding | Reason |
|---|---|---|
| `control.rs` ASCII escaping | duplicates the CLI's private `escape_non_ascii` trio byte-for-byte | the CLI's helper is private and moving it to `sagemcom-api` is a cross-crate API change; the daemon copy is byte-tested, and a later consolidation can move both |
| `state.rs::store_status` | the derived status fields are also recomputed in `status_snapshot` | write-only duplication, no observable divergence; simplifying changes the `Status` shape for RE9's CLI consumer |
| `state.rs::{CycleDone, CycleRun}` | parallel shapes with one unreachable `report: None` branch | small and type-checked; collapsing changes the handler's 502 classification |
| `config.rs::scan_keys` | duplicates `deny_unknown_fields` | the scan produces the path-named 400 the design asks for; serde's error has no path |
| `state.rs::{step_literal, wan_literal, reboot_literal}` | duplicate the serde `rename_all` literals | the builders also format the wire body; removing them is a refactor with no behaviour change |
| socket parent ownership | `HOME` unset skips the uid anchor (mode 0700 remains) | a normal user service always has `HOME`; failing closed would break unusual deployments. DESIGN names the mode as the boundary |
| `control::bind` | fs/bind are blocking inside an async fn at startup | startup-only; a network-backed parent is rare and the runbook places the config locally |
| `probes.rs::link` | `getifaddrs` runs on a worker each cycle | inherited from RE11; DESIGN §3.4 accepts the microsecond-scale enumeration |
| `write_temp` | an 8-attempt collision loop | names already carry pid + a process-wide counter; the error is operator-readable |
| `ControlError` | `{source}` and the source chain both print the cause | display-only; the chain is what the tests assert |
| `Daemon` constructors | `#[expect(clippy::too_many_arguments)]` on two constructors and several report builders | constructors and internal report builders; bundling is cosmetic and would churn the 25 test call sites |
| `ControlError::ParentForeignOwner`, bind `AddrInUse` | not deterministically testable without root or a racing process | pure helpers would test them, but the error mapping is small; recorded for a later pass |

## Safety statement

No test and no command in this PR reboots the modem. Every reboot call site is reachable only
through the `ModemClient` seam, every test uses a recording fake, and the new manual-check origin
prevents a control request from actuating at all. The live daemon was never started; every socket
was a `tempfile` path; the operator acceptance stays deferred until every epic is complete and the
operator is onsite.

## Stage-2 re-validation

| Step | Status |
|---|---|
| `cargo fmt --all --check` | PASS |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | PASS |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | PASS |
| `cargo nextest run -P unit` | PASS — 1289 |
| `cargo nextest run -P functional` | PASS — 287 |
| llvm-cov line / branch (unit+functional merged, `src/main\.rs$` excluded) | PASS — 95.81 % / 91.70 % (1000 branches) |
| `cargo deny` / `cargo audit --db` / `cargo machete` / `cargo hack` | PASS |
| `gitleaks git --all` | PASS |
| `./scripts/fixtures-verify.sh` | PASS — 90 fixtures |
