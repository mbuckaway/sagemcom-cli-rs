> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE12 · Control plane over a Unix socket

You are the executing agent for epic **`RE12`** of `sagemcom-cli-rs`. You own the daemon's local
control plane: the UDS lifecycle, `GET /v1/status`, `GET|PUT /v1/config`, `POST /v1/check`,
`POST /v1/reboot` (mock-only), `POST /v1/stop`, and the error envelope. Why it matters: this is the
only control surface, it must never listen on TCP, and a stray `curl` must not be able to reboot the
modem.

This prompt is 1:1 with `docs/epic-task-sheets/12-RE12-control-plane.md`: same `RT108`–`RT114`, same
`RFR-n` traces, same gate.

### The reboot boundary

- `/v1/reboot` is implemented, but **every test uses a mock client**. You never point it at a live
  modem, and you never run `sagemcom daemon reboot --yes` or `POST /v1/reboot` against one.
- `confirm: true` is required; 400 without it, 409 at the cap, 502 on modem failure.
- The operator's live exercise is `runbooks/live-acceptance.md` §7.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes; 90/90
line+branch non-zero never excluded.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §1.1, §1.4, §2.2, §3 `RE12`, §4 `RE12` (RT108–RT114), §4.0 (`RFR-7`,
   `RFR-32`, `RFR-68`, `RFR-69`), §5.3 (control-plane security).
3. `docs/ARCHITECTURE.md` — §6.3, §7.6, §9 (ADR-005), §2 (C2).
4. `docs/DESIGN.md` — §11.1 (transport/lifecycle), §11.2 (endpoints), §11.3 (discovery), §12.3
   (error body), §17 item 7/9.
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §6.3 (manual reboot), §6.4 (all eight rows), §6.7.
7. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §5, §11.
8. Source-oracle files: none; the spec is `DESIGN.md` §11 and `PARITY.md` §6.4.
9. Source-oracle tests: none.
10. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
11. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `docs/runbooks/live-acceptance.md` (read only).

## Mission

Deliver, in order:

1. **RT108** — UDS lifecycle. Trace `RFR-69`. Acceptance: parent 0700, stale unlink, bind, chmod
   0600, clean unlink; live socket never unlinked; second bind fails; no TCP.
2. **RT109** — `GET /v1/status`. Trace `RFR-69`. Acceptance: every field and timestamp format
   asserted; clock-free formatter unit-tested; no secret.
3. **RT110** — `GET|PUT /v1/config`. Trace `RFR-69`. Acceptance: one-field patch; 400 with field;
   atomic write; `restart_required` without rebind.
4. **RT111** — `POST /v1/check`. Trace `RFR-69`. Acceptance: 200/409/502; `try_lock`; snapshot
   written.
5. **RT112** — `POST /v1/reboot`. Traces `RFR-69`, `RFR-7`, `RFR-68`. Acceptance: 202/400/409/502;
   mock records one call on 202 and none on 400/409; **mock-only**.
6. **RT113** — `POST /v1/stop` and error body. Traces `RFR-69`, `RFR-32`. Acceptance: 200 then
   unlink/exit; byte-asserted error body; ASCII escape.
7. **RT114** — real-UDS suite. Trace `RFR-69`. Acceptance: all eight §6.4 rows; no TCP; reboot mock.

**Epic exit.** `RE12.P1`: mode bits and stale/live distinction asserted; a second daemon fails
clearly; no TCP. `RE12.P2`: every §6.4 row tested; reboot mock-only; status UTC RFC 3339 without
`chrono`.

**Entry condition.** `RE11.P1` Exit. If `RE11` is not merged, stop with `BLOCKING: RE11.P1 not green —
the daemon loop and state do not exist.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT108 → RT114 order; per task the failing integration test,
  files, acceptance command; the endpoint table; the mock-client design for RT112; the `OPEN:` list.
- **Topic branch:** `topic/re12-control-plane`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** all `tdd-rust-writer`; serial inside `control.rs`/`state.rs`; RT114 last.
- **Do not invent APIs.** The wire contract is `DESIGN.md` §11.2: the eight endpoints and their
  status codes, the `{"confirm":true}` body, the `{"error":{"type","message","field"?}}` envelope, the
  `restart_required` flag. Do not add a token, TLS, or a TCP fallback.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed errors; the endpoint body is the CLI envelope; a validation error names its field.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
  Timestamps are formatted without `chrono`.
- Pin promotion: `axum`/`tokio` already present; no new crate.
- TDD placement/naming: integration (`-P integration`) over a real temp-dir UDS; unit for the
  formatter and error body. Names follow the §6.4 rows (`control_socket_lifecycle`, `control_status`,
  `control_config_put`, `control_check_busy`, `control_reboot_requires_confirm`, `control_reboot_cap`,
  `control_stop`, `control_error_body`).
- Security: socket 0600; parent 0700; optional peer-uid 403; no secret in status/config.
- Copyright: standard header.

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
- **Branch / PR / merge gate** — `topic/re12-control-plane`, one PR per epic, squash-merge, delete
  the branch; required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

## Validation gate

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
a live client. The `expect` ban is enforced by clippy's `expect_used = deny`: each of the five
production `expect` sites carries an `#[expect(clippy::expect_used, reason = …)]`, so the grep here
stops at `unwrap(`.

## Definition of done

- All 7 tasks done with acceptance demonstrated.
- All eight §6.4 rows are `match` with their named integration tests here; the reboot row is
  mock-only.
- Socket mode 0600, parent 0700, stale/live distinction asserted; no TCP listener.
- The status body is UTC RFC 3339 without `chrono`.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- No `BLOCKING:`/`todo!()`; every `OPEN:` closed with evidence.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (the router, the lifecycle, the state
snapshot, the error body); parity evidence (eight rows + test names + coverage + count); `OPEN:`
decisions; or the exact `BLOCKING:` line and the last green commit SHA.
