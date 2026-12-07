# Epic task sheet — RE4 · Reboot (mocked), speed test, logs and WAN status

| Field | Value |
|---|---|
| Epic | `RE4` |
| Phase(s) | `RE4.P1`, `RE4.P2` |
| Milestone | `M3`, feeder to `M5` |
| Size | M (7 tasks) |
| Owner role(s) | `tdd-rust-writer`; `shell-code-writer` (RT52); operator |
| Status | `merged` |
| Topic branch | `topic/re4-actions-logs-wan` |
| Plan refs | `PROJECTPLAN.md` §1.1 (hard rule), §3 RE4, §4 RE4, §4.0 (`RFR-6`–`RFR-9`, `RFR-29`, `RFR-30`); `PARITY.md` §3.1, §5.4, §5.5, §7.3; `DESIGN.md` §10.2, §15.4; `runbooks/live-acceptance.md` |

## 1 Objective & outcome

The library gains the three non-idempotent actions and the two remaining reads: legacy and REST
`reboot` (mocked in every agent-run test), `run_speed_test` and `get_speed_test_results`,
`get_logs`'s two-step GET, and `get_wan_status` with the `WanStatus` model. The operator gets a
separate, operator-only pre/post procedure for the live reboot; **no agent executes it**.

Exact ownership: `client.rs` (`reboot`, `run_speed_test`, `get_logs`, `get_wan_status`),
`models.rs::WanStatus`, and `scripts/operator/reboot-acceptance.sh` + its documentation.

Non-goals: no CLI reboot command (RE8.P3), no daemon actuator (RE11), no live reboot in CI or in any
agent-run test, no log-text byte parity (semantic by design).

## 2 Prerequisites & entry criteria

- `RE3.P2` Exit and the policy layer from `RE1.P2` green.
- `RE4.P2` entry: the `WanStatus` xpath decision is recorded (`docs/spikes/`, `PARITY.md` §7.3). If
  it is not, RT50 may proceed only with the leaves the plan fixes and must record the unresolved
  leaves as `OPEN:`, not invent them.
- The reboot `BLOCKING:` (live acceptance not executed) is **expected to remain open**. It gates the
  operator transcript and M9 cutover, not the mocked implementation.
- Scope guards: no agent-run test may contain a real host, a live socket to the router/modem, or a
  `reboot` call that is not a mock or `--dry-run`; no task may invoke `client.reboot()`,
  `POST /v1/reboot`, or `sagemcom system reboot` against a live modem.

## 3 Task breakdown

### RT46 — `reboot` legacy and REST [PORT]

- **Build:** The legacy `reboot` action on `Device` with `parameters: {"source":"GUI"}` and
  `ConnectorOnly`; the REST `POST /api/v1/device/reboot`; never retry after a disconnect.
- **Dev-steps:**
  - Red: write the mocked action-shape test and the after-send no-retry test with a mock/fake
    transport.
  - Green: implement the legacy and REST paths behind the `ConnectorOnly` policy.
  - Refactor: one action builder; the policy is a parameter, not a branch.
  - Validate: a simulated `ServerDisconnected` after send yields zero retries.
- **Acceptance:** a mocked transport asserts one action with the exact shape; a simulated
  `ServerDisconnected` after send yields zero retries; REST posts the right path
  (`client.py:882-895,241-251`). **Every test is mock-only; the agent does not execute a reboot.**
  The live acceptance path is operator-only (`docs/runbooks/live-acceptance.md`).
- **RFR-trace:** `RFR-7` — row `reboot` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT47 — Reboot contract tests, all mocked [TEST]

- **Build:** Add the tests named in `DESIGN.md` §15.4 — `api_reboot_action`, `api_reboot_connector_only`,
  `api_reboot_rest` — asserting exactly one send and no live socket.
- **Dev-steps:**
  - Red: write the three tests before the helper they need.
  - Green: wire the mock/fake transport.
  - Refactor: one recording mock shared by the three.
  - Validate: adding a retry after send makes a test fail.
- **Acceptance:** every test uses a mock/fake transport; the suite fails if a retry is added after
  send; no test contains a real host (`DESIGN.md` §15.4).
- **RFR-trace:** `RFR-7` — row `reboot` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT48 — Speed test and results [PORT]

- **Build:** `run_speed_test(block_traffic)` as `speedTestClient` on
  `Device/IP/Diagnostics/SpeedTest` with `{"BlockTraffic": bool}` and `ConnectorOnly`; parse
  `speed_test.history` into `SpeedTestResult` rows.
- **Dev-steps:**
  - Red: write the action-shape test and the history-parse test.
  - Green: implement the action and the parse.
  - Refactor: reuse RT41's history reader.
  - Validate: an empty history is `[]`; RD-1 applies.
- **Acceptance:** the action test asserts the boolean parameter and no retry after send; an empty
  history is `[]`; RD-1 applies (`client.py:899-925`; `models.py:171-190`).
- **RFR-trace:** `RFR-8`, `RFR-29` — rows `run_speed_test`, `get_speed_test_results`,
  `SpeedTestResult`.
- **Agent:** `tdd-rust-writer`.

### RT49 — `get_logs` two-step GET [PORT]

- **Build:** Send `getVendorLogDownloadURI`, then perform a separate unauthenticated, non-retried GET
  of the returned URI; return the text.
- **Dev-steps:**
  - Red: write the two-request test with the fake modem.
  - Green: implement both steps.
  - Refactor: the second GET uses the raw transport, not the envelope path.
  - Validate: a non-200 second GET is surfaced, not swallowed.
- **Acceptance:** a fake modem proves two requests and that the second has no envelope/auth header;
  a non-200 second GET is surfaced as the oracle does (`client.py:866-880`).
- **RFR-trace:** `RFR-6` — row `get_logs` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT50 — `get_wan_status` and `WanStatus` [PORT]

- **Build:** Read `Device/IP/Interfaces/Interface[Alias="IP_DATA"]`, map `status`, `ifname`,
  `last_change_secs`, IPv4/IPv6 lists, prefixes and stats; unknown leaves stay absent.
- **Dev-steps:**
  - Red: write the parse test against a captured/synthesized `IP_DATA` reply.
  - Green: implement the projection.
  - Refactor: one leaf map; unknown leaves are `None`, never defaults.
  - Validate: an unknown leaf yields `None`.
- **Acceptance:** a captured/synthesized `IP_DATA` reply parses; an unknown leaf yields `None`, not
  a default; the xpath set is the one recorded by the WanStatus decision (`cli.py:880-917`;
  `DESIGN.md` §5.2).
- **RFR-trace:** `RFR-9`, `RFR-30` — rows `get_wan_status`, `WanStatus`.
- **Agent:** `tdd-rust-writer`.

### RT51 — Logs/WAN/speed-test suite [TEST]

- **Build:** Add the logs two-GET test, the WAN fixture test and the speed-test result tests; label
  every synthesized fixture `oracle: false`.
- **Dev-steps:**
  - Red: enumerate the three rows as failing tests.
  - Green: wire the fixtures.
  - Refactor: one fixture loader with the `oracle` flag.
  - Validate: the logs test asserts redaction of captured text.
- **Acceptance:** the three rows have named in-gate tests; the logs test asserts redaction of any
  captured text; the WAN test never opens a live connection.
- **RFR-trace:** `RFR-6`, `RFR-8`, `RFR-9`, `RFR-30` — rows `get_logs`, `run_speed_test`,
  `get_speed_test_results`, `get_wan_status`, `WanStatus`.
- **Agent:** `tdd-rust-writer`.

### RT52 — Operator reboot-acceptance procedure [DOC]

- **Build:** The pre/post script and checklist for the live reboot (uptime/`reboot_count`, WAN up,
  internet probe, ~5-minute return window), marked operator-only; it refuses the **live** path when
  `AGENT=1`, when `CI=1`, or without an explicit `--i-am-the-operator` flag. `--help` and `--dry-run`
  stay available under those guards because they send nothing (matching
  `docs/runbooks/live-acceptance.md`).
- **Dev-steps:**
  - Red: write the refusal tests (`--help`, `--dry-run`, `AGENT=1`, `CI=1`).
  - Green: implement the script with the guard and a send-nothing dry run.
  - Refactor: one guard function, called before any client is constructed.
  - Validate: `--help`/`--dry-run` exit 0 and send nothing; the `AGENT=1`/`CI=1` refusals of the
    live path exit non-zero.
- **Acceptance:** `--help`/`--dry-run` exit 0 and send nothing; `AGENT=1` and `CI=1` refuse only the
  live path (they still allow `--help`/`--dry-run`, which send nothing) and that refusal exits
  non-zero; the script is linked from `docs/runbooks/live-acceptance.md`, `PINS.md`
  (`### Operator-only`) and `PARITY.md` §5.5; no agent task invokes the live mode (`AGENTS.md`;
  ADR-009). The live execution is the operator's, per `runbooks/live-acceptance.md`.
- **RFR-trace:** `RFR-7` — row `reboot` (§3.1).
- **Agent:** `shell-code-writer` (operator executes the live mode).

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-6` | RT49, RT51 | §3.1 `get_logs` |
| `RFR-7` | RT46, RT47, RT52 | §3.1 `reboot` |
| `RFR-8` | RT48, RT51 | §3.1 `run_speed_test`, `get_speed_test_results` |
| `RFR-9` | RT50, RT51 | §3.1 `get_wan_status` |
| `RFR-29` | RT48 | §3.4 `SpeedTestResult` |
| `RFR-30` | RT50, RT51 | §3.4 `WanStatus` |

## 4 TDD protocol

Unit tests own the action shapes, the policy (with a mock), the WAN projection and the speed-test
parse. Integration tests own the logs two-GET against the fake modem. Every reboot test is a mock or
a `--dry-run`; a test that would need a live modem is not written — the operator procedure covers it.

Fixture sourcing: the WAN reply is a read-only capture (`live-readonly`) or a synthesized shape
labelled `oracle: false`; the speed-test fixture is synthesized; `logs_shape.json` is redacted, never
byte-asserted.

Negative matrix: after-send `ServerDisconnected` → zero retries; non-200 second logs GET surfaced;
unknown WAN leaf → `None`; empty history → `[]`; `"false"` → `false` (RD-1); `AGENT=1` and `CI=1`
refuse the operator script.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded. A skipped reboot test is
`BLOCKING:`, never a pass.

## 5 CI updates

No new workflow. The `unit` and `integration` profiles grow. The `smoke` profile gains no new test:
`operator_live_reboot` is operator-only and never CI (`CI-AND-RELEASE.md` §4.9). The required
context remains `Gate success`.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; `CODINGSTANDARDS-SHELL.md` for RT52.

Repeat verbatim:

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
- **Branch / PR / merge gate** — `topic/re4-actions-logs-wan`, one PR, squash-merge, delete;
  required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: unchanged. Error types: the reboot path returns the oracle's accepted-reply type; a
post-send transport error is surfaced, never retried. Async boundary: `Transport` is mocked in every
reboot test. Pin promotion: no new crate is needed.

## 7 Validation required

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

All must exit 0, except the deliberate `AGENT=1`/`CI=1` refusals, which must exit non-zero. The
`--dry-run` run must send nothing (the `PATH` run proves no client is on it); the PR body states
this and lists every test file that mentions a reboot, with the mock or `--dry-run` that makes it
safe.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT46–RT51 |
| `shell-code-writer` | RT52 |
| operator (human) | executes the live procedure in `runbooks/live-acceptance.md`; no agent does |

Sequential-writer rule: one writer inside `sagemcom-api` for RT46–RT51. RT46 → RT47 serial; RT48
reuses RT41's parser; RT49 → RT50 → RT51 serial at the suite level. RT52 is a disjoint shell artifact
and may run in parallel with RT46–RT51.

## 9 PR & merge

- Branch `topic/re4-actions-logs-wan`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the mocked reboot evidence (`api_reboot_action`,
  `api_reboot_connector_only`, `api_reboot_rest`); the explicit statement that no live reboot was
  issued; the WAN decision and the `oracle: false` labels; the transcript status (not executed);
  coverage and test count; every `OPEN:`.
- Green-check: `Gate success` only. The live reboot transcript is not a merge condition for this
  epic; it is an M5/M9 cutover condition.

## 10 Deployment steps

No deployment. `scripts/operator/reboot-acceptance.sh` is committed but never run by CI. The
operator procedure is linked from `PARITY.md` §5.4–§5.7 and `runbooks/live-acceptance.md`; the runbook
remains the authority for the live sequence.

## 11 Exit criteria

`RE4.P1` Exit:

- [x] Every reboot test in `DESIGN.md` §15.4 is present and mocked.
- [x] No test opens a live connection to the modem.
- [ ] The reboot rows are promotable except the operator transcript. **Not promotable until** a
  committed `reboot_dry_run.json` fixture exists (RE14 capture list).

`RE4.P2` Exit:

- [x] Logs and WAN rows have in-gate tests.
- [x] A live-readonly WAN fixture exists from the redacted capture (the sheet's earlier
  `oracle: false` wording is superseded by the recorded live-readonly decision).
- [x] RT52's operator procedure is documented and the agent never runs it.
- [x] The live-reboot `BLOCKING:` is restated for M5/M9.

Status line: `2026-12-07 — RE4 merged (PR #20, branch deleted); unit 421 / integration 30; 97.46%
lines / 93.08% branches; 15 fixtures; reboot, run_speed_test, get_logs, get_wan_status and
WanStatus unverified; the live reboot acceptance has not been executed and remains operator-only.`

## 12 Open questions & risks

**Open questions**

- `Closed — WanStatus xpath set — the plan fixes the IP_DATA interface but not every leaf
  (PROJECTPLAN §1.4, PARITY.md §7.3) — evidence: cli.py:880-917, DESIGN.md §5.2.` Decision: the set is
  closed per `PARITY.md` §7.3 (`PARITY.md:955`); the committed live-readonly capture
  `wan_ip_data.json` carries every projected leaf, and unknown leaves stay `None`.
- `Closed — operator-script location — PROJECTPLAN §3 RE4 names no path; the runbook is
  docs/runbooks/live-acceptance.md — evidence: RT52 says "pre/post script", `PARITY.md` §5.4–§5.7
  links the doc.` Decision: `scripts/operator/reboot-acceptance.sh`.

**Risks**

- `R-1` an agent or test issues a live reboot — mitigation: every test mock-only; the script refuses
  `AGENT=1`; the URL grep guard; the PR states no live reboot was issued.
- `R-7` a reboot is sent twice after a dropped connection — mitigation: RT46/RT47 assert zero retries
  after send.
- `R-6` WanStatus xpath set incomplete — mitigation: unknown leaves absent; the daemon treats unknown
  as skip.
- `R-17` operator availability — mitigation: the epic ships mocked evidence; the transcript blocker
  stands and is restated.
