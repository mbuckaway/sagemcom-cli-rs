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
