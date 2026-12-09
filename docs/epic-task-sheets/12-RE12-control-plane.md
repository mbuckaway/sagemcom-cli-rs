# Epic task sheet — RE12 · Control plane over a Unix socket

| Field | Value |
|---|---|
| Epic | `RE12` |
| Phase(s) | `RE12.P1`, `RE12.P2` |
| Milestone | `M7` |
| Size | M (7 tasks) |
| Owner role(s) | `tdd-rust-writer` |
| Status | `merged` |
| Topic branch | `topic/re12-control-plane` (deleted; squash `c3de00b`, PR #28) |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE12, §4 RE12, §4.0 (`RFR-32`, `RFR-68`, `RFR-69`, `RFR-7`); `PARITY.md` §6.4; `DESIGN.md` §11 |

## 1 Objective & outcome

An operator can query and reconfigure a running daemon over the local socket: the UDS lifecycle
(parent 0700, stale unlink, bind, chmod 0600, clean unlink), `GET /v1/status`, `GET|PUT /v1/config`,
`POST /v1/check`, `POST /v1/reboot` (mock-only), `POST /v1/stop`, and the error envelope. Why it
matters: this is the only control surface, and it must never listen on TCP or let a stray `curl`
reboot the modem without `confirm: true`.

Exact ownership: `crates/sagemcom-daemon/src/{control,state}.rs` and their tests, plus the refactor
in `daemon.rs`, `policy.rs`, `config.rs`, `lib.rs`, `Cargo.toml` and the existing unit/functional
suites (the shared state, cycle lock and socket need them).

Non-goals: no CLI daemon client (RE9), no service install (RE13), no live reboot, no TCP, no token,
no TLS.

## 2 Prerequisites & entry criteria

- `RE11.P1` Exit (the loop exists). The shared status snapshot and the shared cycle lock are built in
  RE12 Phase 1; the control plane reads that snapshot.
- Scope guards: real-UDS integration tests only; the reboot endpoint uses a mock client in every
  test; no TCP listener; the socket is 0600; a live socket is never unlinked.
- **Binding only in `daemon::run`:** every existing daemon test builds `DaemonConfig::default()`,
  whose socket path is the operator's platform default. A test constructor must never bind; UDS
  tests take an explicit `tempfile` path.

## 3 Task breakdown

### RT108 — UDS lifecycle [PORT]

- **Build:** Create the parent 0700, unlink a stale socket, bind, chmod 0600, serve, unlink on clean
  shutdown; never unlink a live socket; an optional peer-uid check returns 403 on mismatch; no TCP
  listener.
- **Dev-steps:**
  - Red: mode-bits, stale/live distinction and unlink-on-shutdown tests.
  - Green: implement the lifecycle.
  - Refactor: one bind helper with the mode set before the first accept.
  - Validate: a second bind fails with a clear error.
- **Acceptance:** an integration test asserts mode 0600, the stale/live distinction and the
  unlink-on-shutdown; a second bind fails with a clear error (`DESIGN.md` §11.1).
- **RFR-trace:** `RFR-69` — §6.4 UDS lifecycle row.
- **Agent:** `tdd-rust-writer`.

### RT109 — `GET /v1/status` [PORT]

- **Build:** Return the documented snapshot (uptime, last check with steps, consecutive failures, last
  reboot, reboots/24 h, cooldown remaining, WAN state, version) with UTC RFC 3339 timestamps without
  `chrono`.
- **Dev-steps:**
  - Red: a real-UDS test asserting every field and the timestamp format.
  - Green: implement the endpoint and a clock-free formatter.
  - Refactor: the formatter is unit-tested separately.
  - Validate: no secret appears.
- **Acceptance:** a real-UDS test asserts every field and the timestamp format; a clock-free formatter
  is unit-tested; no secret appears (`DESIGN.md` §11.2).
- **RFR-trace:** `RFR-69` — §6.4 status row.
- **Agent:** `tdd-rust-writer`.

### RT110 — `GET`/`PUT /v1/config` [PORT]

- **Build:** Return the effective config redacted; apply a partial patch, reject `null`, validate,
  persist atomically, swap in memory, and return `restart_required` for a socket-path change.
- **Dev-steps:**
  - Red: one-field PUT test; invalid-value 400 test; socket-change restart-required test.
  - Green: implement both verbs.
  - Refactor: one validation path shared with startup.
  - Validate: a socket change does not rebind.
- **Acceptance:** a PUT of one field changes only that field; an invalid value returns 400 with the
  field name; the file is written atomically; a socket change does not rebind (`DESIGN.md` §11.2).
- **RFR-trace:** `RFR-69` — §6.4 config rows.
- **Agent:** `tdd-rust-writer`.

### RT111 — `POST /v1/check` [PORT]

- **Build:** Run one cycle synchronously; 200 with the result, 409 when a cycle is running, 502 on
  modem failure; use `try_lock`, never a queue.
- **Dev-steps:**
  - Red: busy 409 test; modem-failure 502 test; success snapshot test.
  - Green: implement the endpoint.
  - Refactor: one lock path shared with the scheduler.
  - Validate: no queue exists.
- **Acceptance:** a busy daemon returns 409; a modem failure returns 502; a successful check writes
  the status snapshot (`DESIGN.md` §11.2, §3.4).
- **RFR-trace:** `RFR-69` — §6.4 check row.
- **Agent:** `tdd-rust-writer`.

### RT112 — `POST /v1/reboot` [PORT]

- **Build:** Require `{"confirm": true}`, return 202, 400 without confirm, 409 at the cap, 502 on modem
  failure; use a mock client in every test and record the reboot in the window.
- **Dev-steps:**
  - Red: four status-code tests against a mock client.
  - Green: implement the endpoint.
  - Refactor: reuse the policy's manual-reboot path.
  - Validate: the mock records one call on 202 and none on 400/409.
- **Acceptance:** the four status codes are asserted; the mock records one call on 202 and none on
  400/409; the live path is operator-only (`DESIGN.md` §11.2; ADR-009;
  `docs/runbooks/live-acceptance.md` §7). **No live client in any test.**
- **RFR-trace:** `RFR-69`, `RFR-7`, `RFR-68` — §6.4 reboot row, §6.3 manual reboot.
- **Agent:** `tdd-rust-writer`.

### RT113 — `POST /v1/stop` and the error body [PORT]

- **Build:** Return 200, unlink the socket and exit 0; all errors use
  `{"error":{"type","message","field"?}}` with the stderr ASCII rule.
- **Dev-steps:**
  - Red: stop-returns-before-exit test; byte-asserted validation error test.
  - Green: implement stop and the error body.
  - Refactor: one error constructor.
  - Validate: a non-ASCII message is ASCII-escaped.
- **Acceptance:** stop returns before exit and the socket disappears; a validation error body is
  byte-asserted; a non-ASCII message is ASCII-escaped (`DESIGN.md` §11.2, §12.3).
- **RFR-trace:** `RFR-69`, `RFR-32` — §6.4 stop/error rows; `errors` (§4.4).
- **Agent:** `tdd-rust-writer`.

### RT114 — Real-UDS control-plane suite [TEST]

- **Build:** Exercise every endpoint, the permission mode, the stale-socket lifecycle, the 409/502
  paths, and the stop/unlink path.
- **Dev-steps:**
  - Red: enumerate the eight §6.4 rows as failing integration tests.
  - Green: wire the suite.
  - Refactor: one temp-dir harness.
  - Validate: the reboot endpoint is mock-only.
- **Acceptance:** every §6.4 row has an in-gate integration test; the reboot endpoint is mock-only; no
  TCP port is opened.
- **RFR-trace:** `RFR-69` — all eight §6.4 rows.
- **Agent:** `tdd-rust-writer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-7` | RT112 | `reboot` (mock only) |
| `RFR-32` | RT113 | §4.4 `errors` |
| `RFR-68` | RT112 | §6.3 manual reboot |
| `RFR-69` | RT108–RT114 | §6.4 all eight rows |

## 4 TDD protocol

Integration tests (`-P integration`) use a real UDS in a temp dir and a fake client. Unit tests own the
timestamp formatter, the config validation and the error body. Every reboot endpoint test uses a mock
client; a test that would need a live modem is not written.

Fixture sourcing: JSON bodies are the documented shapes from `DESIGN.md` §11.2; the status snapshot is
asserted field-by-field. No oracle file exists.

Negative matrix: 0600 mode; stale vs live socket; second bind; 409 busy; 502 modem failure; 400
without confirm; 409 at cap; 202 recorded; restart-required on socket change; non-ASCII error; stop
unlinks.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded.

## 5 CI updates

No new workflow or context. The `integration` profile grows; `coverage` covers `control.rs` and
`state.rs`. `Gate success` remains the only required context.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for axum/hyper over UDS.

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
- **Branch / PR / merge gate** — `topic/re12-control-plane`, one PR, squash-merge, delete; required
  context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: unchanged. Error types: the endpoint error body is the CLI envelope; a validation error
names its field. Async boundary: axum over `tokio::net::UnixListener`; the client is a mock in tests.
Pin promotion: `axum`/`tokio` already present; no new crate.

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

`-P integration` and `-P functional` are both `kind(test)`, so the functional run selects the
control suite; a separate `-P integration` run is optional. `cargo audit` takes no `--locked` on the
installed 0.23.0.

Epic-specific:

```sh
if grep -RIn --exclude-dir=target -E 'operator_live_reboot|live_reboot' crates/; then exit 1; fi
! rg -n 'unwrap\(' crates/sagemcom-daemon/src --glob '!**/tests.rs'
! rg -n 'TcpListener|TcpStream' crates/sagemcom-daemon/src/control.rs
! rg -n 'client\.reboot\(\)' crates/sagemcom-daemon/tests
```

All must exit 0; the three `rg` checks must find no match. The reboot endpoint tests call a mock, not
the live client. The `expect` ban is enforced by clippy's `expect_used = deny`: the five production
`expect` sites (`state.rs:291,297,303`, `control.rs:227,905`) each carry an
`#[expect(clippy::expect_used, reason = …)]`, so a new bare `expect` fails the clippy gate. The
original grep also flagged the sanctioned sites, which is why it is narrowed to `unwrap(` here.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT108–RT114 |

Sequential-writer rule: one writer inside `sagemcom-daemon`. RT108 → RT109 → RT110 → RT111 → RT112 →
RT113 serial; RT114 last.

## 9 PR & merge

- Branch `topic/re12-control-plane`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the eight §6.4 rows with test names; the socket mode/lifecycle
  evidence; the mock-only reboot evidence; the no-TCP proof; coverage and test count; every `OPEN:`.
- Green-check: `Gate success` only.

## 10 Deployment steps

No deployment; the daemon is started only by the operator. Artifacts land: UDS lifecycle, status,
config, check, reboot (mock), stop/error body, the integration suite.

## 11 Exit criteria

`RE12.P1` Exit:

- [x] An integration test asserts the mode bits and the stale/live distinction
  (`control_socket_lifecycle`).
- [x] A second daemon on the same socket exits with a clear error. The library-level
  `control::bind` live-socket refusal is tested; the process-level variant now also fails at bind
  before login (bind precedes the login), and the operator can observe it in the runbook.
- [x] No TCP listener exists (the epic `rg` and the suite assert a Unix socket).

`RE12.P2` Exit:

- [x] Every §6.4 row has an in-gate test (8/8 `match`, real UDS in a temp dir).
- [x] The reboot endpoint is mock-only (the fake records zero calls on 400/409, one on 202).
- [x] The status body is UTC RFC 3339 without `chrono` (pure formatter, five boundary tests).

Status line: `2026-12-09 — RE12 green after the five-way review; 1289 unit / 287 functional; coverage 95.81 % lines / 91.70 % branches (1000 branches); eight §6.4 rows and the §6.3 manual-reboot row match; every reboot path is a mock and a manual /v1/check never actuates; the live exercise is operator-only.`
Status line: `2026-12-09 — RE12 merged as squash c3de00b (PR #28, branch deleted). RE9 Phase 0 corrected the epic-specific expect check: the five production expect sites are clippy-sanctioned under #[expect(clippy::expect_used, reason = …)], so the grep narrows to unwrap( and clippy's expect_used = deny enforces the ban.`

## 12 Open questions & risks

**Open questions**

- `OPEN: peer-uid check availability — DESIGN.md §11.1 and §17 item 7 leave the macOS peer-credential
  API optional — options: implement where the OS exposes it, or document it as hardening — evidence:
  DESIGN.md §11.1, §17 item 7.` Fallback: implement the check where available and return 403 on
  mismatch; otherwise document the gap; record the choice.
- `OPEN: /v1/status timestamp formatter — DESIGN.md §11.2 requires UTC RFC 3339 without chrono; the
  exact formatter is not named — options: a small pure formatter over `SystemTime`, or a `time`-style
  crate — evidence: DESIGN.md §11.2, §17 item 9.` Fallback: the pure formatter; unit-test the
  leap-second-free range; record the choice.

**Risks**

- `R-1` an agent reboots via `/v1/reboot` — mitigation: every test uses a mock client; `confirm: true`
  is required; the live exercise is operator-only.
- `R-9` axum/hyper UDS — proven by RT02; fall back to the hyper `http1` loop only if the spike said so.
- `R-11` the status/config body leaks a secret — mitigation: redacted config; a no-secret assertion.
- `R-8` false green — mitigation: a row flips only with its integration test here.
