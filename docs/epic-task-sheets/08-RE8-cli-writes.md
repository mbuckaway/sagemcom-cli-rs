# Epic task sheet — RE8 · CLI writes, destructive gates and operator-only system reboot

| Field | Value |
|---|---|
| Epic | `RE8` |
| Phase(s) | `RE8.P1`, `RE8.P2`, `RE8.P3` |
| Milestone | `M5` |
| Size | L (10 tasks) |
| Owner role(s) | `tdd-rust-writer`; operator (RT89 live proof only) |
| Status | `in-progress` |
| Topic branch | `topic/re8-cli-writes` |
| Plan refs | `PROJECTPLAN.md` §1.1 (hard rule), §3 RE8, §4 RE8, §4.0 (`RFR-39`, `RFR-40`, `RFR-41`–`RFR-50`, `RFR-53`, `RFR-59`, `RFR-7`); `PARITY.md` §4.2, §4.3, §4.4, §4.5, §5.5; `DESIGN.md` §12.3, §12.4, §15.4 |

## 1 Objective & outcome

An operator can change configuration and run destructive commands behind `--yes`, with `--dry-run`
previews that send nothing. Every write leaf emits the oracle action, every destructive path exits 6
without `--yes`, and `sagemcom system reboot` exists with a mocked-only test; its live proof is the
operator's transcript, never an agent action.

Reboot testing is deferred until all epics are complete and the operator is onsite. No agent executes
`system reboot --yes` or `rpc … reboot --yes`; no live reboot test file is created.

Exact ownership: `crates/sagemcom-cli/src/commands.rs` write leaves, the `--yes`/`--dry-run` gate, and
`system reboot` (command + mocked test only).

Non-goals: no live destructive action in any test; no daemon actuator (RE11); no service command
(RE13). The library's reboot path is RE4's and already mocked.

## 2 Prerequisites & entry criteria

- `RE7.P3` Exit: the read surface and self-introspection are green; no stub command exists.
- `RE8.P3` entry: the live-reboot `BLOCKING:` recorded (operator transcript not executed). RT89
  proceeds with the command and mocked tests; the transcript is not this epic's deliverable.
- Scope guards: an agent-run test may not contain a real host or a live send; `--dry-run` proves zero
  HTTP requests; no destructive command is registered without its exit-6 test; no live reboot.
  Reboot testing is deferred until all epics are complete and the operator is onsite. No agent
  executes `system reboot --yes` or `rpc … reboot --yes`; no live reboot test file is created.

## 3 Task breakdown

### RT80 — `set` and `parse_value` [PORT]

- **Build:** `-t auto/str/int/bool/json` parsing and the `setValue` action with `--dry-run`.
- **Dev-steps:**
  - Red: one test per type plus the dry-run zero-send test.
  - Green: implement the parser and the action.
  - Refactor: one coercion function, inverse of RT37's.
  - Validate: `auto` matches the oracle's order.
- **Acceptance:** each type parses to the oracle value; `auto` matches the oracle's order; a dry-run
  sends nothing and prints the action (`cli.py:170-188,376-394`).
- **RFR-trace:** `RFR-53` — rows `set XPATH VALUE -t …`, `--dry-run` (§4.2, §4.4).
- **Agent:** `tdd-rust-writer`.

### RT81 — `add` and `delete` [PORT]

- **Build:** `addChild` with `--uid` and `deleteChild` with `--dry-run`; `delete` without `--yes` exits
  6 and sends nothing.
- **Dev-steps:**
  - Red: action-shape test; exit-6 zero-request test; `--yes` one-action test.
  - Green: implement both leaves.
  - Refactor: one destructive-gate helper.
  - Validate: exit 6 with zero requests.
- **Acceptance:** the action shape is asserted; exit 6 is asserted with zero requests; `--yes` sends
  exactly one action (`cli.py:395-415`).
- **RFR-trace:** `RFR-53`, `RFR-39` — rows `add`, `delete`, `destructive commands`.
- **Agent:** `tdd-rust-writer`.

### RT82 — `rpc` and `batch` [PORT]

- **Build:** Arbitrary RPC with `KEY=VAL`/`--json`, the `reboot`/`reinitialize` `--yes` gate `[O]`, and
  batch execution with per-action results and the destructive gate.
- **Dev-steps:**
  - Red: exit-6 tests for the two methods; per-action batch test; dry-run zero-send.
  - Green: implement both.
  - Refactor: one destructive-method predicate shared with RT87/RT89.
  - Validate: `--dry-run` sends nothing.
- **Acceptance:** `rpc` without `--yes` exits 6 for the two methods; `batch` reports per-action
  outcomes; `--dry-run` sends nothing (`cli.py:416-462`).
- **RFR-trace:** `RFR-53`, `RFR-39`, `RFR-40` — rows `rpc`, `batch`, `destructive commands`,
  `--dry-run`.
- **Agent:** `tdd-rust-writer`.

### RT83 — `host` write leaves [PORT]

- **Build:** `rename`, `set-type`, `forget` with dry-run and the `--yes` gate on `forget`.
- **Dev-steps:**
  - Red: one action test per leaf; `forget` exit-6 test.
  - Green: implement the writes.
  - Refactor: reuse RT71's resolver.
  - Validate: dry-run prints the action.
- **Acceptance:** each emits the documented xpath/parameter; `forget` exits 6 without `--yes`; a
  dry-run prints the action (`cli.py:630-660`).
- **RFR-trace:** `RFR-41`, `RFR-39` — rows `host rename/set-type/forget`.
- **Agent:** `tdd-rust-writer`.

### RT84 — `wifi` write leaves [PORT]

- **Build:** `set`, `radio-set`, `wps`, `scan` with their flags and dry-run.
- **Dev-steps:**
  - Red: one action test per leaf.
  - Green: implement the writes.
  - Refactor: one optional-parameter builder.
  - Validate: a partial `set` sends only supplied parameters.
- **Acceptance:** each action shape is asserted; a partial `set` sends only supplied parameters;
  `scan` returns the action, not a fabricated result (`cli.py:709-880`).
- **RFR-trace:** `RFR-42` — rows `wifi set/radio-set/wps/scan`.
- **Agent:** `tdd-rust-writer`.

### RT85 — `dhcp` and `portfw` write leaves [PORT]

- **Build:** `reserve`, `unreserve`, `set`, and `portfw add/rm/enable/disable`; `unreserve`/`rm`
  require `--yes`.
- **Dev-steps:**
  - Red: one action test per leaf; destructive pair exit-6 tests.
  - Green: implement the writes.
  - Refactor: one UID-list handler for `rm`/`enable`/`disable`.
  - Validate: a non-MAC identifier resolves a host.
- **Acceptance:** each emits the documented action; the destructive pair exits 6 without `--yes`; a
  non-MAC identifier resolves a host (`cli.py:999-1236`).
- **RFR-trace:** `RFR-43`, `RFR-44`, `RFR-39` — rows `dhcp reserve/unreserve/set`,
  `portfw add/rm/enable/disable`.
- **Agent:** `tdd-rust-writer`.

### RT86 — `dmz`, `firewall`, `ddns`, `upnp` and active `diag` writes [PORT]

- **Build:** `dmz set/off`, `firewall level/ping`, `ddns set`, `upnp on/off` and active `diag
  ping/traceroute/nslookup/arping/dhcp-servers/speedtest`.
- **Dev-steps:**
  - Red: one action test per leaf; unknown-interface exit-7 test.
  - Green: implement the writes.
  - Refactor: one boolean-parameter helper.
  - Validate: every command honours `--dry-run`.
- **Acceptance:** each action is asserted; an unknown firewall interface exits 7; every command
  honours `--dry-run` (`cli.py:1237-1681`).
- **RFR-trace:** `RFR-45`, `RFR-46`, `RFR-47`, `RFR-48`, `RFR-49` — the group write leaves.
- **Agent:** `tdd-rust-writer`.

### RT87 — `leds on/off`, `system factory-reset`, `system password` [PORT]

- **Build:** The write forms with `--yes` on the destructive ones.
- **Dev-steps:**
  - Red: action tests; exit-6 tests for each destructive path.
  - Green: implement the writes.
  - Refactor: reuse the destructive gate.
  - Validate: `leds` sets `LedPowerSaving`; factory reset sends `reinitialize`; password sends
    `changeClearPassword`.
- **Acceptance:** `leds` sets `LedPowerSaving`; factory reset sends `reinitialize`; password sends
  `changeClearPassword`; each destructive path exits 6 without `--yes` (`cli.py:1476-1493,1614-1681`).
- **RFR-trace:** `RFR-59`, `RFR-50`, `RFR-39` — rows `leds`, `system factory-reset`,
  `system password`, `destructive commands`.
- **Agent:** `tdd-rust-writer`.

### RT88 — Write-path suite [TEST]

- **Build:** Assert dry-run shapes, confirmation gates and zero HTTP requests on every `--dry-run`;
  include a batch with one destructive and one non-destructive action.
- **Dev-steps:**
  - Red: enumerate every write leaf as a failing test.
  - Green: wire the suite.
  - Refactor: one helper asserts "zero requests on dry-run".
  - Validate: a missing `--yes` is exit 6 and zero sends.
- **Acceptance:** every write leaf has a test; a missing `--yes` is exit 6 and zero sends; no test
  executes a live action.
- **RFR-trace:** `RFR-39`, `RFR-40`, `RFR-53`, `RFR-41`–`RFR-49` — all write leaves.
- **Agent:** `tdd-rust-writer`.

### RT89 — `system reboot` command and operator gate [PORT]

- **Build:** The command with `--dry-run` and `--yes`; every automated test uses a mock transport and
  asserts zero live sends; it reuses RT52's pre/post procedure for the operator's live proof.
- **Dev-steps:**
  - Red: the `--dry-run` action-shape test and the mocked `--yes` one-POST test.
  - Green: implement the command.
  - Refactor: the confirmation gate is the same helper as RT81/RT82/RT87.
  - Validate: a mocked `--yes` test asserts one POST; no live socket.
- **Acceptance:** `system reboot --dry-run` prints the exact action; a mocked `--yes` test asserts one
  POST; the RT52 script is flagged operator-only and refuses an agent context; the live transcript is
  RT52's operator deliverable, not this task's (`cli.py:1619-1625`; ADR-009;
  `docs/runbooks/live-acceptance.md`). **No agent executes the live command.** `[O]` The live proof
  waits for the operator. Reboot testing is deferred until all epics are complete and the operator is
  onsite. No agent executes `system reboot --yes` or `rpc … reboot --yes`; no live reboot test file
  is created.
- **RFR-trace:** `RFR-50`, `RFR-7` — rows `system reboot`, `reboot`.
- **Agent:** `tdd-rust-writer` (writes; operator executes the live proof).

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-7` | RT89 | §3.1 `reboot` (mock/operator) |
| `RFR-39` | RT81, RT82, RT83, RT85, RT87, RT88 | §4.4 `destructive commands` |
| `RFR-40` | RT82, RT88 | §4.4 `--dry-run` |
| `RFR-41` | RT83, RT88 | `host rename/set-type/forget` |
| `RFR-42` | RT84, RT88 | `wifi set/radio-set/wps/scan` |
| `RFR-43` | RT85, RT88 | `dhcp reserve/unreserve/set` |
| `RFR-44` | RT85, RT88 | `portfw add/rm/enable/disable` |
| `RFR-45` | RT86, RT88 | `dmz set/off` |
| `RFR-46` | RT86, RT88 | `firewall level/ping` |
| `RFR-47` | RT86, RT88 | `ddns set` |
| `RFR-48` | RT86, RT88 | `upnp on/off` |
| `RFR-49` | RT86, RT88 | active `diag` writes |
| `RFR-50` | RT87, RT89 | `system factory-reset/password/reboot` |
| `RFR-53` | RT80, RT81, RT82, RT88 | §4.2 `set`, `add`, `delete`, `rpc`, `batch` |
| `RFR-59` | RT87, RT88 | `leds` write |

## 4 TDD protocol

Functional tests (`assert_cmd`) own every write leaf's action shape, exit code and dry-run. The
"zero HTTP requests on `--dry-run`" assertion is a shared helper, not copied per test. Every mocked
`--yes` test records exactly one send.

Fixture sourcing: write actions use `--dry-run` shape captures (`[D]` in `PARITY.md`) and synthesized
cases for the 61 untested leaves; no live write is captured. A destructive action's shape is asserted
from the oracle's dry-run only.

Negative matrix: missing `--yes` → exit 6 and zero sends for every destructive leaf; unknown firewall
interface → 7; partial `wifi set`; `scan` returns the action; `batch` with one destructive action
gated; `--dry-run` zero requests; a mocked `system reboot --yes` one POST.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded. A write leaf with no test
is `BLOCKING:` for this epic's exit.

## 5 CI updates

No new workflow or context. The `unit` profile grows with every write test; `coverage` covers the
write paths. The `smoke` profile still has no test; `operator_live_reboot` is operator-only and never
CI (`CI-AND-RELEASE.md` §4.9).

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for Click bool flag pairs and
`ctx.obj`/`expose_value=False`.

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
- **Branch / PR / merge gate** — `topic/re8-cli-writes`, one PR, squash-merge, delete; required
  context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: unchanged. Error types: confirmation → 6, not-found → 7, router → 4. Async boundary:
writes call the library primitive; no protocol code in the CLI. Pin promotion: no new crate expected.

## 7 Validation required

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo nextest list -P unit --locked --message-format json > "${TMPDIR:-/tmp}/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/unit-list.json"
cargo nextest list -P functional --locked --message-format json > "${TMPDIR:-/tmp}/functional-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/functional-list.json"
cargo nextest run -P unit --locked --no-fail-fast
cargo nextest run -P functional --locked --no-fail-fast
cargo +nightly-2026-11-05 llvm-cov clean --workspace
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P unit --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P functional --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov report --branch --json \
  --ignore-filename-regex 'src/main\.rs$' --output-path target/llvm-cov.json
jq -e '.data[0].totals.lines.percent >= 90
  and .data[0].totals.branches.percent >= 90
  and .data[0].totals.branches.count > 0' target/llvm-cov.json
cargo deny --locked --config deny.toml check
cargo audit --db /tmp/sagemcom-audit-advisory-db
cargo machete
cargo hack check --rust-version --workspace --all-targets --locked
./scripts/fixtures-verify.sh
```

Epic-specific:

```sh
! rg -n '\.(unwrap|expect)\(' crates/sagemcom-cli/src crates/sagemcom-api/src --glob '!**/tests.rs'
cargo build --workspace --locked
./target/debug/sagemcom system reboot --dry-run
./target/debug/sagemcom delete Device/DeviceInfo/SerialNumber; test $? -eq 6
./target/debug/sagemcom rpc Device reboot; test $? -eq 6
```

All must exit 0 except the two deliberate refusals, which must exit exactly 6. The `--dry-run` must
send nothing and print the `{dry_run:true,actions:[…]}` shape; the PR body records that no live send
occurred. **Do not run `sagemcom system reboot --yes`.**

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT80–RT89 |
| operator (human) | executes the live reboot proof per `runbooks/live-acceptance.md`; no agent does |

Sequential-writer rule: one writer inside `sagemcom-cli`. RT80 → RT82 (generic writes), RT83 → RT86
(group writes), RT87 (system writes), RT88 (suite), RT89 (system reboot). `commands.rs` is one compile
unit; no parallel tasks.

## 9 PR & merge

- Branch `topic/re8-cli-writes`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the write-leaf table with action shapes and exit-6 proofs; the
  dry-run zero-request evidence; the mocked `system reboot` one-POST evidence; the statement that no
  live destructive action or reboot was executed; coverage and test count; every `OPEN:`.
- Green-check: `Gate success` only. The live transcript is not a merge condition; it is M5/M9
  cutover evidence and remains the operator's.

## 10 Deployment steps

No deployment. Artifacts land: generic writes (`commands.rs`), group writes, system writes, the
write-path suite, `system reboot` (mocked). The operator procedure is `runbooks/live-acceptance.md`;
this epic does not run it.

## 11 Exit criteria

`RE8.P1` Exit:

- [x] Every §4.5 write and §4.2 raw-write row has a test.
- [x] A test asserts zero HTTP requests on `--dry-run`.
- [x] Exit 6 is asserted for each destructive path.

`RE8.P2` Exit:

- [x] Every write leaf in §4.3 has a test.
- [x] Destructive leaves exit 6 without `--yes`.
- [x] No task executes a live action.

`RE8.P3` Exit:

- [x] The mocked test asserts one action and zero live sends.
- [x] The operator transcript is recorded or the cutover blocker stands.
- [x] `PARITY.md` §8 item 10 (no agent reboot) passes its grep.

Reboot testing is deferred until all epics are complete and the operator is onsite. No agent executes
`system reboot --yes` or `rpc … reboot --yes`; no live reboot test file is created.

Status line: `2026-12-06 — RE8 pending; live reboot remains operator-only and unexecuted.`
`2026-12-08 — RE8 tasks RT80–RT89 green; 999 unit / 230 functional / 1 doc test; 97.92 % lines /
94.29 % branches (sagemcom-cli crate, merged unit+functional); 71 fixtures; mocked reboot only; live
reboot deferred until all epics complete and the operator is onsite; PR pending.`

## 12 Open questions & risks

**Open questions**

- `Closed — system reboot --dry-run body — the plan fixed the action shape (method reboot, xpath
  Device, parameters.source GUI) but not the exact stdout wrapper beyond {dry_run:true,actions:[…]} —
  evidence: cli.py:1619-1625, docs/spikes/06-reboot-dry-run.md.` Decision: RT06's literal 96-byte
  shape — the single-line `{"dry_run":true,"actions":[{"method":"reboot","xpath":"Device",
  "parameters":{"source":"GUI"}}]}` payload plus its trailing newline (95 + 1 bytes).
  `test_cli_system_reboot_dry_run_matches_rt06_bytes_and_sends_nothing` byte-compares it, and the
  generic `{dry_run:true,actions:[…]}` renderer is not used for this leaf.
- `Closed — destructive-method set for batch — DESIGN.md §12.4 names deleteChild, reboot, reinitialize;
  RT82 said "destructive actions" without listing — evidence: DESIGN.md §12.4, cli.py:442-462.`
  Decision: the three named methods, in one predicate (`commands.rs::is_destructive`); no
  factory-reset alias is added. `system password` gates through `requires_confirmation`, not the
  method set, because `changeClearPassword` is not destructive (`cli.py:1643-1664`).

**Risks**

- `R-1` an agent or test issues a live reboot — mitigation: every test mock-only; `--dry-run` zero
  sends; the operator script refuses `AGENT=1`; the PR states no live reboot. Reboot testing is
  deferred until all epics are complete and the operator is onsite. No agent executes
  `system reboot --yes` or `rpc … reboot --yes`; no live reboot test file is created.
- `R-10` 61 untested write leaves drift — mitigation: every synthesized case cites its source
  function; dry-run shapes for writes.
- `R-8` false green — mitigation: exit 6 and zero-send assertions are part of each row's test.
- `R-17` operator availability — mitigation: the transcript blocker stands; the mocked proof is the
  epic's deliverable.
