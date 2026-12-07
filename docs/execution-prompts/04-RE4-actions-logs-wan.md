> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE4 · Reboot (mocked), speed test, logs and WAN status

You are the executing agent for epic **`RE4`** of `sagemcom-cli-rs`. You own the library's three
non-idempotent actions and two reads: legacy and REST `reboot` under `ConnectorOnly`,
`run_speed_test`/`get_speed_test_results`, `get_logs`'s two-step GET, and `get_wan_status` with the
`WanStatus` model. You also own the **operator-only** pre/post procedure for the live reboot. Why it
matters: these are the actions that can drop the link, so their policy and their test boundary are
the safety contract of the whole product.

This prompt is 1:1 with `docs/epic-task-sheets/04-RE4-actions-logs-wan.md`: same `RT46`–`RT52`, same
`RFR-n` traces, same gate.

### The reboot boundary — read this twice

- **You will not reboot the modem. Ever.** You do not run `client.reboot()`, `POST /v1/reboot`,
  `sagemcom system reboot`, `sagemcom daemon reboot`, or the operator script's live mode.
- Every reboot test uses a mock or a fake transport and asserts exactly one send. A `--dry-run`
  serializes the action and sends nothing.
- The live acceptance is the operator's, exactly as written in
  `docs/runbooks/live-acceptance.md`. You may read that file, write the pre/post script, and review a
  transcript. You may not execute it.
- The carried `BLOCKING:` "the live reboot acceptance test has not been executed" is expected to
  stay open in this epic. It gates M5/M9, not your mocked tests.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes;
90/90 line+branch non-zero never excluded; the pinned oracle is the only source of behaviour.

## Read first (in order)

1. `AGENTS.md` — the hard "never reboot" rule.
2. `docs/PROJECTPLAN.md` — §1.1 (the hard rule), §1.4 (the two carried blockers), §2.2, §3 `RE4`,
   §4 `RE4` (RT46–RT52), §4.0 (`RFR-6`, `RFR-7`, `RFR-8`, `RFR-9`, `RFR-29`, `RFR-30`), §5.1, §5.7.
3. `docs/ARCHITECTURE.md` — §2 (C1), §7.4 (reboot), §9 (ADR-004, ADR-009), §10.
4. `docs/DESIGN.md` — §5.2 (WanStatus), §8 (retry), §10.2 (WAN step), §15.4 (reboot tests).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §2.2–§2.3, §3.1 `reboot`, `run_speed_test`, `get_speed_test_results`,
   `get_logs`, `get_wan_status`, §3.4 `WanStatus`, §5.4 (agent-safe captures), §5.5 (operator-only),
   §5.6 (synthesized), §7.3.
7. `docs/runbooks/live-acceptance.md` — read only; it is the authority for the operator sequence.
8. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §4.9 (suites outside the gate), §5, §8.
9. Source-oracle files:
   - `vendor/python-sagemcom-api/sagemcom_api/client.py` (`:232-251` retry, `:866-895` logs/reboot,
     `:899-925` speed test)
   - `vendor/python-sagemcom-api/sagemcom_api/models.py` (`:171-190`)
   - `vendor/saltrouter-cli/src/saltrouter_cli/cli.py` (`:880-917` WAN projection, `:1619-1625`
     system reboot)
10. Source-oracle tests:
    - `vendor/python-sagemcom-api/tests/unit/test_request_retries.py`
    - `vendor/python-sagemcom-api/tests/unit/test_client_basic.py` (reboot/logs/speed-test areas)
    - `vendor/python-sagemcom-api/tests/conftest.py`
11. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`; `CODINGSTANDARDS-SHELL.md` for
    RT52.
12. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`.

## Mission

Deliver, in order:

1. **RT46** — legacy and REST `reboot` under `ConnectorOnly`. Trace `RFR-7`. Acceptance: one mocked
   action with `{"source":"GUI"}` on `Device`; zero retries after send; REST posts the right path.
   **Mock-only; do not execute.**
2. **RT47** — mocked reboot contract tests (`api_reboot_action`, `api_reboot_connector_only`,
   `api_reboot_rest`). Trace `RFR-7`. Acceptance: exactly one send; no live socket; adding a retry
   fails the suite.
3. **RT48** — `run_speed_test` and `get_speed_test_results`. Traces `RFR-8`, `RFR-29`. Acceptance:
   `BlockTraffic` boolean asserted; no retry after send; empty history `[]`; RD-1 applies.
4. **RT49** — `get_logs` two-step GET. Trace `RFR-6`. Acceptance: two requests; the second has no
   envelope/auth header; a non-200 second GET is surfaced.
5. **RT50** — `get_wan_status` and `WanStatus`. Traces `RFR-9`, `RFR-30`. Acceptance: `IP_DATA` reply
   parses; unknown leaf → `None`; the xpath set is the recorded decision.
6. **RT51** — logs/WAN/speed-test suite. Traces `RFR-6`, `RFR-8`, `RFR-9`, `RFR-30`. Acceptance:
   named in-gate tests; logs text redacted; no live connection.
7. **RT52** — operator reboot-acceptance procedure. Trace `RFR-7`. Acceptance: `--help`/`--dry-run`
   exit 0 and send nothing; refuses `AGENT=1`, `CI=1`, or a missing `--i-am-the-operator`; the live
   mode is the operator's, per the runbook.

**Epic exit.** `RE4.P1`: every `DESIGN.md` §15.4 reboot test is present and mocked; no live
connection; the reboot rows are not promotable until a committed `reboot_dry_run.json` fixture exists
(RE14 capture list). `RE4.P2`: logs and WAN rows have in-gate tests; the WAN fixture is the landed
live-readonly capture `wan_ip_data.json` (`kind: live-readonly`), not a synthesized `oracle: false`
shape; RT52's procedure is documented and never run by an agent; the live-reboot `BLOCKING:` is
restated.

**Entry condition.** `RE3.P2` Exit and the `RE1.P2` policy layer green. For `RE4.P2`, verify the
WanStatus decision is recorded; if not, implement only the leaves the plan fixes and record the rest
as `OPEN:`.

## Rules of engagement

- **Plan mode first.** Plan contents: RT46 → RT52 order; per task the failing test, files, acceptance
  command; the mock design for every reboot test; the WAN leaf table; the `OPEN:` list. The plan must
  state, for every test that names `reboot`, what makes it mock-only.
- **Topic branch:** `topic/re4-actions-logs-wan`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** RT46–RT51 `tdd-rust-writer`; RT52 `shell-code-writer`; the live mode is the
  operator's. One writer at a time inside `sagemcom-api`.
- **Do not invent APIs.** Mirror the source: `reboot`, `Device`, `{"source":"GUI"}`, `speedTestClient`,
  `Device/IP/Diagnostics/SpeedTest`, `{"BlockTraffic": bool}`, `getVendorLogDownloadURI`,
  `Device/IP/Interfaces/Interface[Alias="IP_DATA"]`, `speed_test.history`. Keep wire strings
  verbatim.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, leave green at
  the last completed task, report. The WanStatus set and the live-reboot transcript are the carried
  blockers here.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed `thiserror` errors; a post-send transport error is surfaced, never retried.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
- Pin promotion: exact pins on first use; no new crate is expected here.
- Clocks/crypto: the retry delay and the speed-test timestamp use the injected seams; `TZ=UTC` in
  tests.
- TDD placement/naming: unit for action shapes, policy, the WAN parse and the REST parsers through
  the `Transport` seam; integration for the logs two-GET. The three reboot test names are fixed by
  `PARITY.md` §3.1: `api_reboot_action`, `api_reboot_connector_only`, `api_reboot_rest`.
- Security: logs text is redacted before any assertion or fixture write; no credential in a
  transcript; the operator script never prints the password or auth key.
- Copyright: standard header on every new file.

Shared defaults, restated verbatim (the plan's defaults; do not reference the plan instead):

- **Method and writer** — strict TDD, tests first; `tdd-rust-writer` per task, PR fixes by
  `pr-fix-rust-writer`.
- **Coverage** — 90% line and 90% branch for Rust (branch for Python/TypeScript, line for
  Kotlin/Swift, line+branch+method for C#); non-zero count; never excluded, lowered, or vacuous.
- **Oracle** — the pinned source tree (`python-sagemcom-api` v1.6.0 = `3759c4c…`,
  `saltrouter-cli` `2a1303c…`); port behaviour, not vibes; every row cites the pin, never `main`.
- **Fixtures** — captured from the pin, committed, compared with snapshots or exact asserts.
- **Toolchain** — edition 2024, `resolver = "3"`, `rust-version = "1.88"`, rustc 1.100.1;
  `nightly-2026-11-05` for coverage and Kani.
- **Panics** — `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in library code.
- **Dependencies** — library first, exact pins, promote on first use; rejected crates:
  `async-trait`, `chrono`, `ureq` (in the async app), `plist`, `sd-notify`, `tonic`/`prost`, any
  OpenSSL/system TLS.
- **Branch / PR / merge gate** — `topic/re4-actions-logs-wan`, one PR per epic, squash-merge, delete
  the branch; required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

## Validation gate

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo nextest list -P unit --locked --message-format json > "${TMPDIR:-/tmp}/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/unit-list.json"
cargo nextest run -P unit --locked --no-fail-fast
cargo nextest run -P integration --locked --no-fail-fast
cargo +nightly-2026-11-05 llvm-cov nextest -P unit --locked --branch \
  --ignore-filename-regex 'src/main\.rs$' --fail-under-lines 90
cargo +nightly-2026-11-05 llvm-cov report --branch --json \
  --output-path target/llvm-cov.json
jq -e '.data[0].totals.lines.percent >= 90 and .data[0].totals.branches.percent >= 90' \
  target/llvm-cov.json
cargo deny --locked --config deny.toml check
cargo audit --locked
cargo machete
cargo hack check --rust-version --workspace --all-targets --locked
./scripts/fixtures-verify.sh
```

Epic-specific:

```sh
! rg -n 'unwrap\(|expect\(' crates/sagemcom-api/src
./scripts/operator/reboot-acceptance.sh --help
./scripts/operator/reboot-acceptance.sh --dry-run
PATH=/usr/bin:/bin ./scripts/operator/reboot-acceptance.sh --dry-run
AGENT=1 ./scripts/operator/reboot-acceptance.sh --i-am-the-operator; test $? -ne 0
CI=1 ./scripts/operator/reboot-acceptance.sh --i-am-the-operator; test $? -ne 0
```

All must exit 0 except the deliberate `AGENT=1`/`CI=1` refusals. The `--dry-run` sends nothing (the
`PATH` run proves no client is on it). Do not run any other mode of the operator script.

## Definition of done

- All 7 tasks done with acceptance demonstrated.
- `reboot` is promotable only for its mocked shape; the live transcript row stays blocked and is
  restated. `run_speed_test`, `get_speed_test_results`, `get_logs`, `get_wan_status`, `WanStatus` are
  `match` only with their named gate tests and the fixture labels recorded.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- The PR states: no live reboot was issued; every reboot-named test is a mock or `--dry-run`; the
  operator procedure is linked and unexecuted.
- No `todo!()`; every `OPEN:` closed with evidence; the live-reboot `BLOCKING:` restated.

## Finish

Hand back: branch + PR link; pinned toolchain; stable seams (`ConnectorOnly` policy, the WAN model,
the logs two-step, the operator guard); parity evidence (row keys + test names + fixture labels +
coverage + count); the live-reboot blocker line; `OPEN:` decisions; or the exact `BLOCKING:` line and
the last green commit SHA.
