# Epic task sheet — RE11 · Daemon loop, policy and mocked reboot actuator

| Field | Value |
|---|---|
| Epic | `RE11` |
| Phase(s) | `RE11.P1`, `RE11.P2` |
| Milestone | `M6` |
| Size | M (7 tasks) |
| Owner role(s) | `tdd-rust-writer`; `shell-code-writer` (RT107); operator |
| Status | `merged` |
| Topic branch | `topic/re11-daemon-runtime-policy` (deleted; squash `e0c7bfd`, PR #27) |
| Plan refs | `PROJECTPLAN.md` §1.1 (hard rule), §3 RE11, §4 RE11, §4.0 (`RFR-7`, `RFR-9`, `RFR-67`, `RFR-68`); `PARITY.md` §6.2, §6.3; `DESIGN.md` §3.4, §10.2–§10.7, §15.4 |

## 1 Objective & outcome

An operator can run the daemon continuously: it logs in once, runs one cycle per interval without
overlap, re-logs in on an auth/session error without counting a failure, shuts down cleanly on
SIGTERM/SIGINT, and reboots the modem only when the policy allows — threshold, cooldown and rolling
24 h cap. Every reboot is a mock in agent-run tests; the operator runs the live acceptance.

Exact ownership: `crates/sagemcom-daemon/src/{daemon,client,policy}.rs` and their test modules, the
re-login path, the reboot actuator, and the cycle test suite. `state.rs` was **not** delivered here;
the shared status snapshot is RE12's. RT107 writes the operator checklist only.

Non-goals: no control-plane endpoints (RE12), no service install (RE13), no live reboot in any test.

## 2 Prerequisites & entry criteria

- `RE10.P2` Exit and `RE3`/`RE4` API methods green (`get_wan_status`, the mocked `reboot`).
- The policy window is in-memory; a daemon restart clears it — the safe direction, recorded in
  `DESIGN.md` §10.3.
- Scope guards: cycles never overlap; the cycle counts at most one failure; a link-down cycle makes
  zero reboots; every test uses paused time and a mock client; no live modem.

## 3 Task breakdown

### RT101 — Daemon startup, login and re-login [PORT]

- **Build:** Parse args, load/validate config, load the secret, log in once (auth → exit 3, network →
  exit 5), and re-login mid-run on an auth/session error without counting a failure; three consecutive
  re-login failures exit 3.
- **Dev-steps:**
  - Red: mock-client exit-code tests; no-count-on-re-login test; three-failure exit test.
  - Green: implement startup and re-login.
  - Refactor: one login path for startup and mid-run.
  - Validate: no password is logged; the in-memory session is never the CLI cache.
- **Acceptance:** a mock client proves the exit codes and the no-count rule; no password is logged;
  the in-memory session is never the CLI cache (`DESIGN.md` §10.6).
- **RFR-trace:** `RFR-67` — §6.2 rows as consumed by the loop; §6.1 secret row.
- **Agent:** `tdd-rust-writer`.

### RT102 — Scheduler, coalescing, signals and shutdown [PORT]

- **Build:** Run a cycle on the interval with the tick polled only between cycles
  (`MissedTickBehavior::Delay`, so a missed tick is coalesced and a cycle never overlaps), select on
  tick/watch/SIGTERM/SIGINT, cancel the in-flight probe, `logout` with a 2 s cap, and exit 0 within
  the 8 s deadline. The socket unlink belongs to the control plane and lands with RE12/RT108; the
  shared cycle lock lands with `POST /v1/check` (RE12/RT111).
- **Dev-steps:**
  - Red: paused-time no-overlap test; shutdown-within-deadline test; second-signal test.
  - Green: implement the scheduler and shutdown.
  - Refactor: one select loop; no spawned cycle that outlives shutdown.
  - Validate: shutdown is asserted within the deadline.
- **Acceptance:** a paused-time functional test proves no overlap; shutdown is asserted within the
  deadline; a second signal still exits cleanly (`DESIGN.md` §3.4, §10.7). The socket unlink is
  RE12's; RE11 has no socket to unlink.
- **RFR-trace:** `RFR-67` — §6.2 no-overlap row.
- **Agent:** `tdd-rust-writer`.

### RT103 — WAN step integration [PORT]

- **Build:** Call `get_wan_status` with the API's 15 s timeout from the cycle; map
  `Up`/`Down`/`Unknown`/transport error to the ladder input; an unknown path is `Unknown`, not a
  failure.
- **Dev-steps:**
  - Red: a mock client covering all four outcomes.
  - Green: implement the WAN step.
  - Refactor: one mapping function.
  - Validate: an unknown path lets the site step run.
- **Acceptance:** a mock client covers all four outcomes; a transport error counts as failure; an
  unknown path lets the site step run (`DESIGN.md` §10.2; `RFR-9`).
- **RFR-trace:** `RFR-9`, `RFR-67` — row `get_wan_status`, §6.2 WAN row.
- **Agent:** `tdd-rust-writer`.

### RT104 — Policy decision [PORT]

- **Build:** The pure `decide(now, state, cfg)` with threshold, cooldown freeze and rolling 24 h cap;
  a manual reboot bypasses threshold/cooldown but is recorded and refused at the cap.
- **Dev-steps:**
  - Red: one test per §6.3 row; a cooling/at-cap refusal test.
  - Green: implement the pure policy.
  - Refactor: window pruning in one function.
  - Validate: no reboot is returned while cooling or at the cap.
- **Acceptance:** each §6.3 row has a unit test; a reboot is never returned while cooling or at the
  cap; the window is pruned to 24 h (`DESIGN.md` §10.3).
- **RFR-trace:** `RFR-68` — the first four §6.3 rows.
- **Agent:** `tdd-rust-writer`.

### RT105 — Reboot actuator [PORT]

- **Build:** Wire the policy decision to the API's `reboot` through the client, with a mock in every
  test; reset the counter and enter cooldown on success; a failure is logged and does not retry the
  reboot.
- **Dev-steps:**
  - Red: mock records exactly one call at threshold; link-down zero calls; cooldown zero calls.
  - Green: implement the actuator.
  - Refactor: the actuator takes the client behind the API trait; no direct transport.
  - Validate: no test opens a live connection.
- **Acceptance:** the mock records exactly one call at the threshold; a link-down cycle makes zero
  calls; a cooldown cycle makes zero calls; the test never opens a live connection (`DESIGN.md`
  §10.2–§10.3, §15.4).
- **RFR-trace:** `RFR-68`, `RFR-7` — §6.3 threshold/cooldown rows; `reboot` (mock only).
- **Agent:** `tdd-rust-writer`.

### RT106 — Daemon cycle functional suite [TEST]

- **Build:** Run the loop with paused time and a mock modem/probe set: no reboot on link down, exactly
  one at N failures, no second in cooldown, no 13th in 24 h, no overlap, clean shutdown.
- **Dev-steps:**
  - Red: name each scenario as a failing test.
  - Green: wire the suite.
  - Refactor: one scenario harness.
  - Validate: reboot calls are counted, never executed.
- **Acceptance:** each scenario has a named test; reboot calls are counted, never executed; the suite
  is in the gate.
- **RFR-trace:** `RFR-68` — all five §6.3 rows.
- **Agent:** `tdd-rust-writer`.

### RT107 — Operator daemon acceptance procedure [DOC]

- **Build:** The operator checklist for running the daemon against the live modem: start, observe one
  cycle in `/v1/status`, exercise `POST /v1/reboot` once (operator-only), verify recovery, stop and
  uninstall. The checklist and its refusal guard are committed as a linked runbook section; the exact
  path is recorded in the PR.
- **Dev-steps:**
  - Red: write the refusal conditions (`AGENT=1`; missing operator flag) as tests for the guard.
  - Green: write the checklist and the guard.
  - Refactor: link it from `runbooks/live-acceptance.md` §7 and `PARITY.md` §5.4–§5.7.
  - Validate: no agent step in the checklist issues a reboot.
- **Acceptance:** the procedure is operator-only and refuses an agent context; it records pre/post WAN
  state and the reboot count; the transcript is committed redacted (`PARITY.md` §5.4–§5.7;
  §6.7; `docs/runbooks/live-acceptance.md` §7). The operator executes; no agent does.
- **RFR-trace:** `RFR-68` — §6.3 manual-reboot row; §6.7 operator condition.
- **Agent:** `shell-code-writer` (operator executes).

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-7` | RT105 | §3.1 `reboot` (mock only) |
| `RFR-9` | RT103 | §3.1 `get_wan_status` |
| `RFR-67` | RT101, RT102, RT103 | §6.2 all five rows |
| `RFR-68` | RT104, RT105, RT106, RT107 | §6.3 all five rows |

## 4 TDD protocol

Functional tests (`-P functional`) drive the loop with paused time and a mock client/probe set.
Unit tests own the pure policy. No integration test starts a real daemon; RE12 owns the real-UDS
integration suite.

Fixture sourcing: no oracle; the spec is `DESIGN.md` §10. The cycle scenarios are named tests with a
mock recorder; a reboot is counted, never executed.

Negative matrix: link down → zero reboots, counter unchanged; modem down → short-circuit; WAN unknown
→ sites still run; one failure per cycle; threshold → one reboot, counter 0; cooldown → zero and no
extension; 13th in 24 h → refused; manual reboot at cap → refused; three re-login failures → exit 3;
no overlap; shutdown within deadline.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded. Kani covers
`policy::decide`/`policy::window` in the nightly lane.

## 5 CI updates

No new workflow or context. The `functional` profile grows; the release gate runs it locally
(`CI-AND-RELEASE.md` §4.9). `Gate success` remains the only required context. Kani stays scheduled.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for async select/shutdown and paused time.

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
- **Branch / PR / merge gate** — `topic/re11-daemon-runtime-policy`, one PR, squash-merge, delete;
  required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: unchanged. Error types: startup auth → 3, network → 5; the actuator never retries a
reboot. Async boundary: the tokio multi-thread runtime; the client behind the API trait. Pin
promotion: no new crate expected.

## 7 Validation required

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --doc --workspace --locked
cargo nextest list -P unit --locked --message-format json > "${TMPDIR:-/tmp}/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/unit-list.json"
cargo nextest run -P unit --locked --no-fail-fast
cargo nextest run -P functional --locked --no-fail-fast
cargo +nightly-2026-11-05 llvm-cov clean --workspace
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P unit --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P functional --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov report --branch --json \
  --ignore-filename-regex 'src/main\.rs$' --output-path target/llvm-cov.json
jq -e '.data[0].totals.lines.percent >= 90 and .data[0].totals.branches.percent >= 90
  and .data[0].totals.branches.count > 0' target/llvm-cov.json
cargo deny --locked --config deny.toml check
cargo audit --db /tmp/sagemcom-audit-advisory-db
cargo machete
cargo hack check --rust-version --workspace --all-targets --locked
./scripts/fixtures-verify.sh
```

The coverage block is the CI form (`gate.yml:78-88`): two `--no-report` runs merge into one
report, and the exclusion regex is applied on the report step where cargo-llvm-cov honours it.
`cargo audit` takes no `--locked` on the installed 0.23.0.

Epic-specific:

```sh
if grep -RIn --exclude-dir=target -E 'operator_live_reboot|live_reboot' crates/; then exit 1; fi
! rg -n '\.(unwrap|expect)\(' crates/sagemcom-daemon/src --glob '!**/tests.rs'
! rg -n 'TcpListener|TcpStream' crates/sagemcom-daemon/src/policy.rs
```

All must exit 0; the `rg` checks must find no match. The operator checklist's refusal guard is
exercised in the PR by running its `--help`/`--dry-run` mode and the `AGENT=1` refusal; the PR records
the guard path and both exit codes. Do not run any live mode.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT101–RT106 |
| `shell-code-writer` | RT107 |
| operator (human) | executes the live daemon acceptance; no agent does |

Sequential-writer rule: one writer inside `sagemcom-daemon`. RT101 → RT102 → RT103 serial (loop); RT104
→ RT105 → RT106 serial (policy/actuator/suite); RT107 is a disjoint shell/doc artifact.

## 9 PR & merge

- Branch `topic/re11-daemon-runtime-policy`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the cycle scenario table; the policy table; the reboot-call counts
  (mock only); the statement that no live reboot occurred; coverage and test count; every `OPEN:`.
- Green-check: `Gate success` only. The live daemon acceptance is M9 evidence, not a merge condition.

## 10 Deployment steps

No deployment; the daemon is started only by the operator after RE13. Artifacts land: startup/re-login,
scheduler/shutdown, WAN step, policy, actuator, the cycle suite, the operator checklist.

## 11 Exit criteria

`RE11.P1` Exit:

- [x] A functional test with a mock modem proves no overlap and clean shutdown.
- [x] Three consecutive re-login failures exit 3.
- [x] No test uses a live modem.

`RE11.P2` Exit:

- [x] Every §6.3 row has a unit test. Rows 1–3 are `match`; row 4's policy half is unit-tested
  (the `POST /v1/reboot` endpoint is RE12), row 5's harnesses are written (the nightly lane is RE15).
- [x] The cycle suite asserts exactly one reboot at N failures and zero on link-down.
- [x] The Kani harness is written and `#[cfg(kani)]`-gated, so it runs in the nightly job, not the
  normal gate. The workflow itself is RE15/RT123.
- [x] The operator procedure exists (`scripts/operator/daemon-acceptance.sh`) and refuses an agent
  context; it is unexecuted by any agent.

Status line: `2026-12-09 — RE11 merged as squash e0c7bfd (PR #27, branch deleted); every reboot is mocked (call counts only); 1225 unit / 272 functional; coverage 97.19 % lines / 94.21 % branches (864 branches); the live acceptance is operator-only and deferred until every epic is complete and the operator is onsite.`
Status line: `2026-12-09 — RE12 Phase 0 corrected the ownership line: state.rs is RE12's, not RE11's.`

## 12 Open questions & risks

**Open questions**

- `OPEN: cooldown vs a successful probe — DESIGN.md §10.3 (item 10) records that a successful probe
  does not clear the cooldown, and lists the question as answered; the plan's RT104 repeats the
  freeze — options: keep the freeze, or shorten on success — evidence: DESIGN.md §10.3, §17 item 10.`
  Fallback: keep the freeze exactly as specified; no change without a spec update.
- `OPEN: rolling-window persistence across restart — DESIGN.md §10.3 says the window is in-memory and
  a restart clears it (the safe direction); the plan does not require persistence — options: in-memory
  only, or persist to a 0600 file — evidence: DESIGN.md §10.3, PROJECTPLAN §5.7.` Fallback: in-memory
  as specified; record it in the PR and in the daemon docs.

**Risks**

- `R-1` an agent reboots the modem — mitigation: the actuator is mock-only in tests; the operator
  checklist refuses an agent context; the PR states no live reboot.
- `R-12` a local link flap reboots — mitigation: RT101/RT106 assert zero on link-down.
- `R-7` double reboot after a drop — mitigation: the actuator calls the API's `ConnectorOnly` path
  once; a failure is logged, not retried.
- `R-16` Kani churn — mitigation: nightly-only; pure functions also unit-tested.
