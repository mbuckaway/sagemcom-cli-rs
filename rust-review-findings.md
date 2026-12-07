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
