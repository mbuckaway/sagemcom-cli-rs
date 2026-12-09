# Epic task sheet — RE9 · CLI daemon group (control-plane client)

| Field | Value |
|---|---|
| Epic | `RE9` |
| Phase(s) | `RE9.P1` |
| Milestone | `M7` |
| Size | S (5 tasks) |
| Owner role(s) | `tdd-rust-writer` |
| Status | `in-progress` |
| Topic branch | `topic/re9-daemon-cli` |
| Plan refs | `PROJECTPLAN.md` §2.1–§2.2 (RE9 depends on RE12), §3 RE9, §4 RE9, §4.0 (`RFR-35`, `RFR-70`, `RFR-7`); `PARITY.md` §6.5; `DESIGN.md` §11.2–§11.3 |

## 1 Objective & outcome

An operator can inspect and drive a running daemon from the CLI: `sagemcom daemon status`,
`config show`, `config set`, `check-now`, `reboot --yes`, `stop` — all over a real Unix socket, with
the documented discovery order and error envelope. Why it matters: this is the operator's one-command
answer and the only supported way to drive the daemon.

Exact ownership: `crates/sagemcom-cli/src/daemon_client.rs` and the `sagemcom daemon` command group in
`commands.rs`.

Non-goals: no daemon server code (RE12), no TCP, no token/TLS, no live reboot. `daemon reboot --yes`
posts `{"confirm":true}` to a mock in every test; the operator-only live exercise is documented.

## 2 Prerequisites & entry criteria

- **`RE12.P2` Exit** (the endpoints exist) and `RE6.P2` Exit. This epic runs **after** RE12 despite
  its lower number — the plan's dependency table overrides numbering.
- The control plane's 409 semantics are fixed by `DESIGN.md` §11.2; the CLI exit code for a 409 is an
  `OPEN:` recorded in `PARITY.md` §6.5 and must be settled in this epic's PR.
- Scope guards: no TCP listener; no retry on `check-now` 409; no live daemon reboot; the socket path
  is discovered exactly as `--socket` → `daemon.toml` → platform default.

## 3 Task breakdown

### RT90 — UDS HTTP client and socket discovery [PORT]

- **Build:** A `reqwest` client over a Unix socket, JSON decode, and discovery order `--socket` →
  `[control].socket_path` in `daemon.toml` → platform default; a missing/refused socket exits 5 with
  the typed error.
- **Dev-steps:**
  - Red: write a real-UDS test against a fake daemon; a discovery-precedence test.
  - Green: implement the client and discovery.
  - Refactor: one discovery function used by all six commands.
  - Validate: no TCP listener exists.
- **Acceptance:** a real-UDS test talks to a fake daemon; discovery precedence is asserted; no TCP
  listener exists (`DESIGN.md` §11.3).
- **RFR-trace:** `RFR-70` — row `daemon status` (transport) and §6.5 discovery clause.
- **Agent:** `tdd-rust-writer`.

### RT91 — `daemon status`, `config show`, `config set` [PORT]

- **Build:** The three commands and the daemon's redacted config rendering; surface validation errors
  from `PUT /v1/config` and print `restart_required`.
- **Dev-steps:**
  - Red: one UDS test per command; a validation-error test.
  - Green: implement the three.
  - Refactor: one response renderer.
  - Validate: the config output contains no password.
- **Acceptance:** each command has a UDS test; a validation error keeps the CLI error envelope and exit
  code; the config output contains no password (`DESIGN.md` §11.2).
- **RFR-trace:** `RFR-70` — rows `daemon status`, `daemon config show`, `daemon config set` (§6.5).
- **Agent:** `tdd-rust-writer`.

### RT92 — `daemon check-now` and `daemon stop` [PORT]

- **Build:** Both commands; a 409 from check-now is surfaced with the recorded exit-code decision and
  is not retried; stop returns 200 and waits for the socket to disappear.
- **Dev-steps:**
  - Red: busy-daemon 409 test; stop 200 + gone-socket test.
  - Green: implement both.
  - Refactor: no retry loop; one request per command.
  - Validate: a 409 produces exactly one request.
- **Acceptance:** a busy daemon produces 409 and one request; stop produces 200 and a gone socket; no
  retry loop (`DESIGN.md` §11.2; §6.5).
- **RFR-trace:** `RFR-70`, `RFR-35` — rows `daemon check-now`, `daemon stop`, `exit codes`.
- **Agent:** `tdd-rust-writer`.

### RT93 — `daemon reboot --yes` [PORT]

- **Build:** The command with `confirm: true` only after `--yes`; every test uses a mock daemon and
  asserts zero live sends.
- **Dev-steps:**
  - Red: without-`--yes` exit-6 zero-send test; with-`--yes` exact-body test.
  - Green: implement the command.
  - Refactor: reuse the destructive gate and the daemon client.
  - Validate: the body is exactly `{"confirm":true}`.
- **Acceptance:** without `--yes` the CLI exits 6 and sends nothing; with `--yes` it posts the exact
  body; the operator-only live exercise is documented and never automated (`DESIGN.md` §11.2;
  ADR-009; `docs/runbooks/live-acceptance.md` §7). **No agent executes the live command.**
- **RFR-trace:** `RFR-70`, `RFR-7` — rows `daemon reboot --yes`, `reboot` (§6.5).
- **Agent:** `tdd-rust-writer`.

### RT94 — CLI ↔ daemon integration suite [TEST]

- **Build:** Run the CLI against a fake daemon over a real UDS for all six commands, including the
  400/409/502 paths and the missing-socket path.
- **Dev-steps:**
  - Red: enumerate the six rows and the three error paths.
  - Green: wire the suite.
  - Refactor: one fake-daemon fixture.
  - Validate: no TCP port is opened.
- **Acceptance:** all six §6.5 rows have in-gate tests; no TCP port is opened; the reboot test is
  mock-only.
- **RFR-trace:** `RFR-70` — all six §6.5 rows.
- **Agent:** `tdd-rust-writer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-35` | RT92 | §4.4 `exit codes` (409 decision) |
| `RFR-70` | RT90, RT91, RT92, RT93, RT94 | §6.5 all six rows |
| `RFR-7` | RT93 | reboot (mock only) |

## 4 TDD protocol

Integration tests own the real-UDS client and all six commands. Unit tests own discovery precedence
and the 409/400/502 mapping. Every test uses a temp-dir socket and a fake daemon; no TCP port is
opened.

Fixture sourcing: the fake daemon returns the documented JSON bodies from `DESIGN.md` §11.2; the
status snapshot fields and the error body are asserted field-by-field. No live daemon is needed.

Negative matrix: missing socket → 5; refused socket → 5; 409 on check-now → one request, recorded exit
code; 400 without confirm → 6, zero sends; 502 → the recorded network/router code; `restart_required`
printed; no password in `config show`.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded.

## 5 CI updates

No new workflow or context. The `integration` profile grows; `coverage` covers `daemon_client.rs`.
`Gate success` remains the only required context.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for a sync client over UDS in an async runtime.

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
- **Branch / PR / merge gate** — `topic/re9-daemon-cli`, one PR, squash-merge, delete; required
  context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: unchanged. Error types: a socket/network failure is the typed network error → 5; a
409's exit code is the recorded `OPEN:` decision. Async boundary: `reqwest` over UDS inside the CLI's
current-thread runtime. Pin promotion: `reqwest` already present; no new crate.

## 7 Validation required

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --doc --workspace --locked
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

`-P integration` and `-P functional` are both `kind(test)`, so the functional run selects the new
`daemon_cli` suite and the coverage merge measures it. `cargo audit` takes no `--locked` on the
installed 0.23.0.

Epic-specific:

```sh
test -f crates/sagemcom-cli/src/daemon_client.rs
! rg -n 'unwrap\(|expect\(' crates/sagemcom-cli/src/daemon_client.rs
! rg -n 'TcpListener|TcpStream' crates/sagemcom-cli/src
! grep -RIn --exclude-dir=target -E 'operator_live_reboot|live_reboot' crates/
cargo build --workspace --locked
./target/debug/sagemcom daemon reboot; test $? -eq 6
```

All must exit 0; the file must exist; both `rg` checks and the live-reboot grep must find no match;
the refusal must exit exactly 6.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT90–RT94 |

Sequential-writer rule: one writer inside `sagemcom-cli`. RT90 → RT91 → RT92 → RT93 serial; RT94 last.
No parallel task touches `daemon_client.rs`.

## 9 PR & merge

- Branch `topic/re9-daemon-cli`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the six §6.5 rows with test names; the 409 exit-code decision with
  its evidence; the mock-only reboot evidence; the no-TCP proof; coverage and test count; every
  `OPEN:`.
- Green-check: `Gate success` only.

## 10 Deployment steps

No deployment. Artifacts land: the UDS client (`daemon_client.rs`), the six commands, the integration
suite. The daemon itself deploys via RE13.

## 11 Exit criteria

`RE9.P1` Exit:

- [x] All six §6.5 rows have in-gate tests (`cli_daemon_status`, `cli_daemon_config_show`,
  `cli_daemon_config_set`, `cli_daemon_check_now`, `cli_daemon_reboot_confirm`, `cli_daemon_stop`;
  `-P functional`).
- [x] No TCP listener exists (the epic `rg` and the fake daemon's `UnixListener`).
- [x] The 409 exit-code decision is recorded (exit 4, type `busy`/`cap`, `DESIGN.md` §12.3).
- [x] `daemon reboot` is mock-only; no live execution.

Status line: `2026-12-06 — RE9 pending; starts only after RE12.P2.`
Status line: `2026-12-09 — RE9 started on topic/re9-daemon-cli; RE12 is merged (c3de00b), so the entry condition holds. The 409 exit-code OPEN item is decided in this epic's PR (4, type busy/cap).`
Status line: `2026-12-09 — RE9 green after the full gate: 1342 unit / 322 functional; coverage 95.85 % lines / 91.92 % branches (1040 branches); the six §6.5 rows match; no TCP; every reboot test uses the fake UDS daemon; the live reboot stays operator-only and unexecuted. The five-way review moved the stop poll to tokio::time::sleep, made discovery reject an unknown [control] key instead of falling back, and made the config-show test prove redaction.`

## 12 Open questions & risks

**Open questions**

- `CLOSED 2026-12-09: CLI exit code for a 409 from check-now.` Decided: 4 (router), type
  `busy`/`cap`; `DESIGN.md` §12.3 and `PARITY.md` §6.5 record it. Rationale: the daemon answered
  with a typed envelope; 5 is reserved for an unreachable socket.
- `CLOSED 2026-12-09: socket path precedence.` `--socket` wins over `daemon.toml`, which wins over
  the platform default. A missing `daemon.toml` or a file without `[control].socket_path` falls
  through; a malformed file is exit 2 naming it (`DESIGN.md` §11.3, `daemon_client.rs`).

**Risks**

- `R-1` an agent reboots via the daemon — mitigation: every test uses a mock daemon; `--yes` without a
  live socket cannot reach a modem; the live exercise is operator-only.
- `R-9` axum/hyper UDS shape — already proven by RT02 and RE12; this epic consumes the endpoint.
- `R-11` config output leaks a secret — mitigation: `config show` renders the daemon's redacted config;
  a test asserts no password.
- `R-8` false green — mitigation: a row flips only with its UDS test here.
