> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE9 · CLI daemon group

You are the executing agent for epic **`RE9`** of `sagemcom-cli-rs`. You own `sagemcom daemon status`,
`config show`, `config set`, `check-now`, `reboot --yes`, and `stop`, plus the `reqwest`-over-UDS
client and socket discovery. Why it matters: this is the operator's supported way to inspect and drive
a running daemon; a stray TCP listener or a retried 409 would break the local trust boundary.

This prompt is 1:1 with `docs/epic-task-sheets/09-RE9-daemon-cli.md`: same `RT90`–`RT94`, same
`RFR-n` traces, same gate.

**Sequencing:** this epic runs **after `RE12.P2`** (the endpoints must exist) and after `RE6.P2`,
despite its lower number. Verify `RE12` is merged before starting.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes; 90/90
line+branch non-zero never excluded; no agent reboots the modem.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §2.2 (dependency table: RE9 depends on RE6, RE12), §3 `RE9`, §4 `RE9`
   (RT90–RT94), §4.0 (`RFR-35`, `RFR-70`, `RFR-7`), §5.3 (control-plane security).
3. `docs/ARCHITECTURE.md` — §6.3 (daemon), §7.6 (CLI → daemon), §9 (ADR-005), §2 (C2).
4. `docs/DESIGN.md` — §11.2 (endpoints), §11.3 (socket discovery), §12.3 (exit codes).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §6.5 (all six rows), §6.7 (verification matrix), §2.3.
7. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §5, §11.
8. Source-oracle files: none. This is a self-spec surface (`DESIGN.md` §11); the daemon has no Python
   oracle. Read the daemon's `control.rs` and `state.rs` from RE12 as the contract.
9. Source-oracle tests: none for this surface; the integration tests you write are the proof.
10. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
11. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `docs/runbooks/live-acceptance.md` (read only).

## Mission

Deliver, in order:

1. **RT90** — UDS client and discovery. Trace `RFR-70`. Acceptance: real-UDS test; precedence
   `--socket` → `daemon.toml` → platform default; missing/refused socket exits 5; no TCP.
2. **RT91** — `status`, `config show`, `config set`. Trace `RFR-70`. Acceptance: one UDS test each;
   validation error keeps the envelope/exit; no password in config output.
3. **RT92** — `check-now`, `stop`. Traces `RFR-70`, `RFR-35`. Acceptance: 409 one request and the
   recorded exit code; stop 200 + gone socket; no retry.
4. **RT93** — `daemon reboot --yes`. Traces `RFR-70`, `RFR-7`. Acceptance: without `--yes` exit 6 and
   zero sends; with `--yes` exact `{"confirm":true}` body; mock daemon only.
5. **RT94** — CLI ↔ daemon integration suite. Trace `RFR-70`. Acceptance: six rows; 400/409/502 and
   missing-socket paths; no TCP.

**Epic exit.** All six §6.5 rows have in-gate tests; no TCP listener; the 409 exit-code decision
recorded; `daemon reboot` mock-only.

**Entry condition.** `RE12.P2` Exit and `RE6.P2` Exit. If RE12 is not merged, stop with
`BLOCKING: RE12.P2 not green — the control-plane endpoints do not exist.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT90 → RT94 order; per task the failing UDS test, files,
  acceptance command; the 409 exit-code decision; the discovery table; the `OPEN:` list.
- **Topic branch:** `topic/re9-daemon-cli`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** all `tdd-rust-writer`; serial inside `daemon_client.rs` and the daemon group.
- **Do not invent APIs.** The wire contract is `DESIGN.md` §11.2: `GET /v1/status`, `GET|PUT
  /v1/config`, `POST /v1/check`, `POST /v1/reboot` with `{"confirm":true}`, `POST /v1/stop`, and the
  `{"error":{"type","message","field"?}}` body. Do not add an endpoint, a token, or TLS.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract (`PARITY.md` §6.5 if it is the 409 code) in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report.
- **Reboot rule:** `daemon reboot` is tested against a mock daemon only. Do not start a real daemon and
  do not run `sagemcom daemon reboot --yes` against a live modem. The operator's live exercise is in
  `runbooks/live-acceptance.md` §7.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed errors: socket/network → 5, confirmation → 6, the recorded 409 code.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
- Pin promotion: `reqwest` already present; no new crate.
- TDD placement/naming: integration (`-P integration`) for all six commands over a real UDS; unit for
  discovery. Names follow the §6.5 rows (`cli_daemon_status`, `cli_daemon_check_now`,
  `cli_daemon_reboot_confirm`, …).
- Security: no TCP; no token; `config show` renders redacted config; the socket mode is the daemon's
  responsibility.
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
- **Branch / PR / merge gate** — `topic/re9-daemon-cli`, one PR per epic, squash-merge, delete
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
the refusal must exit exactly 6. Do not run `daemon reboot --yes` against a live socket.

## Definition of done

- All 5 tasks done with acceptance demonstrated.
- All six §6.5 rows are `match` with their named integration tests here; the reboot row is mock-only.
- The 409 exit-code decision is recorded in the PR and in `PARITY.md` §6.5.
- No TCP listener exists.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- No `BLOCKING:`/`todo!()`; every `OPEN:` closed with evidence.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (the daemon client, discovery, the
six commands); parity evidence (six rows + test names + 409 decision + coverage + count); `OPEN:`
decisions; or the exact `BLOCKING:` line and the last green commit SHA.
