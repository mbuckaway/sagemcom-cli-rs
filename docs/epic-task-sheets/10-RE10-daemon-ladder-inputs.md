# Epic task sheet — RE10 · Daemon config, probes and the pure ladder decision

| Field | Value |
|---|---|
| Epic | `RE10` |
| Phase(s) | `RE10.P1`, `RE10.P2` |
| Milestone | `M6` |
| Size | M (6 tasks) |
| Owner role(s) | `tdd-rust-writer` |
| Status | `merged` |
| Topic branch | `topic/re10-daemon-ladder-inputs` (deleted; squash `3613238`, PR #26) |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE10, §4 RE10, §4.0 (`RFR-66`, `RFR-67`); `PARITY.md` §6.1, §6.2; `DESIGN.md` §10.1–§10.5 |

## 1 Objective & outcome

An operator can point the daemon at a modem and get a correct ladder decision: a strict `daemon.toml`
with defaults and validation, the secret loaded from the environment, the local-link/TCP/site probes,
and a pure `decide` function that implements rules 1–6 (policy rules 7–9 are RE11). Why it matters: a
local link fault must never reboot, and the pure decision function is the only place that can
guarantee it.

Exact ownership: `crates/sagemcom-daemon/src/{config,probes,ladder}.rs` and their unit tests.

Non-goals: no scheduler, no policy actuator (RE11), no control plane (RE12), no service commands
(RE13), no reboot call — `decide` returns a decision, it never acts.

## 2 Prerequisites & entry criteria

- `RE0.P1` Exit (workspace and the API crate compile). The daemon crate exists as a stub.
- `RE11` depends on this epic; nothing here may call the modem's reboot.
- Scope guards: no live network in any test (site probes use a local test server, TCP probes use a
  loopback listener); the secret is never logged; no ICMP.

## 3 Task breakdown

### RT95 — `daemon.toml` schema and validation [PORT]

- **Build:** The strict schema (11 fields, defaults, ranges); the unknown-key rejection and the
  password-source check are separate validation rows, and all of it validates before any probe.
- **Dev-steps:**
  - Red: one unit test per §6.1 row and the unknown-key test.
  - Green: implement the schema and `validate`.
  - Refactor: one default table.
  - Validate: a non-positive interval/timeout/threshold fails fast.
- **Acceptance:** each §6.1 row has a unit test; a non-positive interval/timeout/threshold fails fast;
  a port outside 1..=65535 fails; a missing host points at `sagemcom-daemon init` (`DESIGN.md`
  §10.1).
- **RFR-trace:** `RFR-66` — all 13 §6.1 rows.
- **Agent:** `tdd-rust-writer`.

### RT96 — Secret loading and `init` template [PORT]

- **Build:** Load `SAGEMCOM_PASSWORD`/`SAGEMCOM_PW` from the environment or `.env`, wrap in
  `SecretString`, and exit 3 when absent; `init` writes a commented template and refuses to overwrite
  without `--force`.
- **Dev-steps:**
  - Red: missing-secret exit-3 test; `Debug` redaction test; `init` overwrite test.
  - Green: implement the loader and `init`.
  - Refactor: one secret wrapper; `expose_secret()` only at the login call site.
  - Validate: the secret never appears in `Debug` or a log.
- **Acceptance:** a missing secret exits 3; the secret never appears in `Debug` or a log; `init` writes
  no secret and is idempotent only with `--force` (`DESIGN.md` §10.1, §10.8).
- **RFR-trace:** `RFR-66` — §6.1 secret row.
- **Agent:** `tdd-rust-writer`.

### RT97 — Local-link and TCP probes [PORT]

- **Build:** The `!LOOPBACK && UP && (non-link-local IPv4 or IPv6)` predicate with `"auto"` choosing
  the first matching interface by name, and the `TcpStream::connect` probe under
  `probe_timeout_secs`.
- **Dev-steps:**
  - Red: the predicate table test; the TCP timeout test with a loopback listener.
  - Green: implement both probes.
  - Refactor: one interface enumerator.
  - Validate: a timeout does not panic.
- **Acceptance:** a table test covers loopback, link-local v4/v6, down, and a valid interface; the TCP
  probe times out without panicking (`DESIGN.md` §10.4–§10.5).
- **RFR-trace:** `RFR-67` — §6.2 link and modem rows.
- **Agent:** `tdd-rust-writer`.

### RT98 — Site probes [PORT]

- **Build:** Concurrent HTTP GETs with the probe timeout; success is status < 400; the step fails only
  when all sites fail.
- **Dev-steps:**
  - Red: one-success-among-failures test; all-fail test; captive-portal 200 test.
  - Green: implement the concurrent probe.
  - Refactor: one shared probe client.
  - Validate: the local test server proves each case.
- **Acceptance:** a local test server proves one success among failures passes; all-fail fails; a
  captive-portal 200 passes; the shared probe client is used (`DESIGN.md` §10.5).
- **RFR-trace:** `RFR-67` — §6.2 sites row.
- **Agent:** `tdd-rust-writer`.

### RT99 — Pure ladder decision [PORT]

- **Build:** Implement `decide` over the link/modem/WAN/site outcomes with rules 1–6 (policy rules
  7–9 are RE11): link-down skip, modem short-circuit, WAN `Down`/transport counts, WAN `Unknown`
  alone does not, one failure per cycle, success resets.
- **Dev-steps:**
  - Red: one test per rule and per §6.2 row.
  - Green: implement the pure function.
  - Refactor: no clock, no I/O, no allocation in the decision.
  - Validate: the WAN step consumes `get_wan_status` (the input type).
- **Acceptance:** each §6.2 row has a named unit test; the function is pure and clock-free; the WAN
  step consumes `get_wan_status` (`DESIGN.md` §10.2).
- **RFR-trace:** `RFR-67` — all five §6.2 rows.
- **Agent:** `tdd-rust-writer`.

### RT100 — Config/probe/ladder suite [TEST]

- **Build:** Boundary tables for every config field, probe fixtures, and the ladder decision matrix;
  include a Kani harness for `validate`.
- **Dev-steps:**
  - Red: enumerate §6.1–§6.2 rows as failing tests.
  - Green: wire the tables.
  - Refactor: one table helper.
  - Validate: no live modem or network.
- **Acceptance:** all §6.1–§6.2 rows have named tests; the suite runs without a live modem or network;
  Kani runs in the nightly job only (`DESIGN.md` §15.2).
- **RFR-trace:** `RFR-66`, `RFR-67` — all §6.1–§6.2 rows.
- **Agent:** `tdd-rust-writer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-66` | RT95, RT96, RT100 | §6.1 all 13 rows |
| `RFR-67` | RT97, RT98, RT99, RT100 | §6.2 all 5 rows |

## 4 TDD protocol

Unit tests own config validation, the link predicate, the secret loader, and the pure `decide`.
Integration tests own the site probe against a local server and the TCP probe against a loopback
listener. No test reaches a real network.

Fixture sourcing: config fixtures are TOML literals in the tests; probe fixtures are local-server
responses. No oracle file exists; the spec citation is `DESIGN.md` §10 and the §6 row.

Negative matrix: zero/negative interval/timeout/threshold; port 0/65536; empty sites; unknown key;
missing host; missing password → 3; loopback/link-local/down; TCP timeout; one-success sites;
all-fail sites; captive-portal 200; WAN `Unknown` alone; one failure per cycle; success resets.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded. Kani covers
`config::validate` in the nightly lane, not the merge gate.

## 5 CI updates

No new workflow or context. The `unit` profile grows; `coverage` covers the daemon's pure modules.
The Kani harness is added to the scheduled `kani.yml` lane (RT123 owns the workflow); it is not a
required context.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for `getifaddrs`/`TcpStream` boundaries.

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
  OpenSSL/system TLS. `secrecy` is used for the secret; no `plist`/`sd-notify` here.
- **Branch / PR / merge gate** — `topic/re10-daemon-ladder-inputs`, one PR, squash-merge, delete;
  required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: unchanged. Error types: config validation errors carry the field name; a missing secret
is exit 3. Async boundary: probes are async; `decide` is synchronous and pure. Pin promotion:
`secrecy`, `reqwest`, `tokio` exact-pinned; no ICMP crate.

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
! rg -n '\.(unwrap|expect)\(' crates/sagemcom-daemon/src --glob '!**/tests.rs'
! rg -n 'reboot' crates/sagemcom-daemon/src/ladder.rs
! rg -n 'ping|icmp' crates/sagemcom-daemon/src
```

All must exit 0; the three `rg` checks must find no match. `decide` returns a decision, never a reboot
call; ICMP is a named exclusion.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT95–RT100 |

Sequential-writer rule: one writer inside `sagemcom-daemon`. RT95 → RT96 serial (config); RT97 → RT98
→ RT99 serial (probes feed the decision); RT100 last.

## 9 PR & merge

- Branch `topic/re10-daemon-ladder-inputs`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the §6.1 row table with tests; the §6.2 decision matrix; the probe
  evidence (local server/loopback only); the Kani harness location; coverage and test count; every
  `OPEN:`.
- Green-check: `Gate success` only.

## 10 Deployment steps

No deployment. Artifacts land: config and secret (`config.rs`), probes (`probes.rs`), `decide`
(`ladder.rs`), the suite. The daemon is not started by any task.

## 11 Exit criteria

`RE10.P1` Exit:

- [x] Every §6.1 row has a unit test.
- [x] Every probe has a unit/integration test with no live network.
- [x] A missing password exits 3.

`RE10.P2` Exit:

- [x] Each §6.2 row has a named unit test.
- [x] The function is clock-free.
- [x] `decide` is callable without a modem (pure unit tests). The `POST /v1/check` endpoint that
  will call it is RE12/RT111.

Status line: `2026-12-08 — RE10 merged as squash 3613238 (PR #26); 1152 unit / 260 functional / 1 doc test; 97.81 % lines / 94.23 % branches (unfiltered label; the CI-filtered number is in the PR); Kani harness written, nightly lane is RE15/RT123.`
Status line: `2026-12-08 — RE11 Phase 0 audit correction: the link predicate now applies to an explicit interface name; the §6.2 counter clauses moved to §6.3; the TCP timeout claim narrowed to the unroutable no-panic proof.`

## 12 Open questions & risks

**Open questions**

- `Closed — interface enumeration crate — DESIGN.md §10.4 requires a local-link predicate but does
  not name the crate; the plan bans speculative dependencies — options: a getifaddrs binding, a direct
  libc call behind a small module, or an interface-listing crate already present — evidence:
  DESIGN.md §10.4, §2.` Decision: `if-addrs`, exact-pinned `=0.16.0` (MIT OR BSD-3-Clause, both on
  `deny.toml`'s allow list; `cargo deny --locked --config deny.toml check licenses bans sources` is
  green). It is the `getifaddrs` binding RT97 wraps in `probes.rs`; no libc module and no second
  interface crate. `probes.rs::link_up` takes `InterfaceRecord`s, so the predicate stays testable
  without the crate.
- `Closed — daemon.toml default path resolution when XDG vars are unset — DESIGN.md §10.1 and §11.3
  give platform defaults for the socket but not an explicit config fallback order — options:
  `~/.config/sagemcom/daemon.toml`, or an explicit `--config` requirement — evidence: DESIGN.md
  §10.1, §12.6.` Decision: `--config` first, then `$XDG_CONFIG_HOME/sagemcom/daemon.toml` when that
  variable is non-empty, then `$HOME/.config/sagemcom/daemon.toml`; no `HOME` and no `--config` is
  exit 2 with a message naming both. `config::resolve_config_path` implements the order and
  `test_config_config_path_uses_flag`, `test_config_config_path_uses_xdg_config_home`,
  `test_config_config_path_falls_back_to_home`, `test_config_config_path_is_none_without_home` pin
  it; `init` resolves the same path.

**Risks**

- `R-12` the daemon reboots on a local link flap — mitigation: RT99's link-down rule skips and leaves
  the counter unchanged; RT100 tests it.
- `R-9` axum UDS — not this epic; RT02 proved the shape.
- `R-11` secret leakage — mitigation: `SecretString`, exit 3, no log; a `Debug` test.
- `R-16` Kani toolchain churn — mitigation: nightly-only, separate lane; pure functions also unit
  tested.
