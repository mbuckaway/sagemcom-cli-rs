> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE8 · CLI writes, destructive gates and operator-only system reboot

You are the executing agent for epic **`RE8`** of `sagemcom-cli-rs`. You own the write half of the CLI:
generic writes (`set`, `add`, `delete`, `rpc`, `batch`), every group write leaf, the `--yes` and
`--dry-run` gates, and `system reboot` (command plus a mocked test). Why it matters: these commands
change the modem's configuration and two of them can drop the link; the confirmation gate and the
mock-only test boundary are the safety contract.

This prompt is 1:1 with `docs/epic-task-sheets/08-RE8-cli-writes.md`: same `RT80`–`RT89`, same
`RFR-n` traces, same gate.

### The reboot and destructive boundary — read this twice

- **You will not execute `sagemcom system reboot --yes`.** You write the command and its mocked test;
  the live proof is the operator's, per `docs/runbooks/live-acceptance.md`.
- `[O]` You do not execute any live destructive command (`delete --yes`, `forget --yes`, `rm --yes`,
  `factory-reset --yes`, `password --yes`). Every test uses the fake modem or a mock transport.
- `--dry-run` is the only shape proof: it prints `{dry_run:true,actions:[…]}` and sends nothing.
- An agent-run test may not contain a real host or a live socket.

Reboot testing is deferred until all epics are complete and the operator is onsite. No agent executes
`system reboot --yes` or `rpc … reboot --yes`; no live reboot test file is created.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes; 90/90
line+branch non-zero never excluded; the pinned oracle is the only source of behaviour.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §1.1, §1.4, §2.2, §3 `RE8`, §4 `RE8` (RT80–RT89), §4.0 (`RFR-7`,
   `RFR-39`, `RFR-40`, `RFR-41`–`RFR-50`, `RFR-53`, `RFR-59`), §5.1, §5.3.
3. `docs/ARCHITECTURE.md` — §2 (C1), §9 (ADR-009), §7.4.
4. `docs/DESIGN.md` — §12.3 (exit codes), §12.4 (destructive commands), §12.2 (pipeline), §15.4.
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §2.2–§2.3, §4.2 (`set`, `add`, `delete`, `rpc`, `batch`, `system reboot`),
   §4.3 (all write leaves), §4.4 (`destructive commands`, `--dry-run`, `--show-secrets`), §4.5, §5.4
   (`--dry-run` capture is safe), §5.5 (operator-only).
7. `docs/runbooks/live-acceptance.md` — read only.
8. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §4.9, §5, §8.
9. Source-oracle files:
   - `vendor/saltrouter-cli/src/saltrouter_cli/cli.py` (`:129-133` dry-run, `:170-188` parse_value,
     `:376-462` set/add/delete/rpc/batch, `:630-660` host writes, `:709-880` wifi writes,
     `:959-1236` dhcp/portfw writes, `:1237-1681` dmz/firewall/ddns/upnp/diag/system writes,
     `:1619-1625` system reboot)
   - `vendor/saltrouter-cli/src/saltrouter_cli/client.py` (`:245-283` request, `:328-331` rpc)
10. Source-oracle tests:
    - `vendor/saltrouter-cli/tests/test_cli.py`
    - `vendor/saltrouter-cli/tests/test_client.py`
    - `vendor/saltrouter-cli/tests/conftest.py`
11. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
12. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

## Mission

Deliver, in order:

1. **RT80** — `set`/`parse_value`. Trace `RFR-53`. Acceptance: each type parses; `auto` order; dry-run
   zero sends.
2. **RT81** — `add`/`delete`. Traces `RFR-53`, `RFR-39`. Acceptance: shape; exit 6 with zero requests;
   `--yes` one action.
3. **RT82** — `rpc`/`batch`. Traces `RFR-53`, `RFR-39`, `RFR-40`. Acceptance: exit 6 for
   `reboot`/`reinitialize`; per-action batch outcomes; dry-run zero sends.
4. **RT83** — `host` writes. Traces `RFR-41`, `RFR-39`. Acceptance: documented action; `forget` exit
   6; dry-run prints.
5. **RT84** — `wifi` writes. Trace `RFR-42`. Acceptance: shapes; partial `set`; `scan` returns the
   action.
6. **RT85** — `dhcp`/`portfw` writes. Traces `RFR-43`, `RFR-44`, `RFR-39`. Acceptance: actions;
   destructive pair exit 6; non-MAC resolves a host.
7. **RT86** — `dmz`/`firewall`/`ddns`/`upnp`/`diag` writes. Traces `RFR-45`–`RFR-49`. Acceptance:
   actions; unknown interface exit 7; dry-run everywhere.
8. **RT87** — `leds`, `system factory-reset`, `system password`. Traces `RFR-59`, `RFR-50`,
   `RFR-39`. Acceptance: `LedPowerSaving`; `reinitialize`; `changeClearPassword`; exit 6 each.
9. **RT88** — write-path suite. Traces `RFR-39`, `RFR-40`, `RFR-53`, `RFR-41`–`RFR-49`. Acceptance:
   every write leaf tested; exit 6 zero sends; no live action.
10. **RT89** — `system reboot` + operator gate. Traces `RFR-50`, `RFR-7`. Acceptance: dry-run exact
    action; mocked `--yes` one POST; operator script refuses an agent context; the live transcript is
    the operator's.

**Epic exit.** `RE8.P1`: every raw-write row tested; zero requests on dry-run; exit 6 per destructive
path. `RE8.P2`: every group write tested; no live action. `RE8.P3`: mocked one-action test; transcript
recorded or the blocker stands; the no-agent-reboot grep passes.

Reboot testing is deferred until all epics are complete and the operator is onsite. No agent executes
`system reboot --yes` or `rpc … reboot --yes`; no live reboot test file is created.

**Entry condition.** `RE7.P3` Exit. For `RE8.P3`, confirm the live-reboot `BLOCKING:` is recorded; do
not attempt to clear it by running the live command.

## Rules of engagement

- **Plan mode first.** Plan contents: RT80 → RT89 order; per task the failing test, files, acceptance
  command; the write-leaf table with action shapes; the exit-6 matrix; the mock design for RT89; the
  `OPEN:` list.
- **Topic branch:** `topic/re8-cli-writes`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** all `tdd-rust-writer`; `commands.rs` is one compile unit, no parallel tasks;
  the live execution is the operator's.
- **Do not invent APIs.** Mirror the source command names, flags and action shapes: `setValue`,
  `addChild`, `deleteChild`, `rpc`, `batch`, `reinitialize`, `changeClearPassword`, `LedPowerSaving`,
  `UserFriendlyName`, `UserDeviceType`. `[O]` Destructive methods are `deleteChild`, `reboot`,
  `reinitialize` (DESIGN.md §12.4). Reboot testing is deferred until all epics are complete and the
  operator is onsite. No agent executes `system reboot --yes` or `rpc … reboot --yes`; no live reboot
  test file is created.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report. The
  live-reboot item is expected to remain open and is restated, not bypassed.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed errors: confirmation → 6, not-found → 7, router → 4.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
- Pin promotion: no new crate expected.
- TDD placement/naming: functional (`assert_cmd`) per leaf; one shared "zero requests on dry-run"
  helper; the RT89 mocked test asserts one POST.
- Security: no secret in an action or a log; `system password` never echoes the new password.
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
- **Branch / PR / merge gate** — `topic/re8-cli-writes`, one PR per epic, squash-merge, delete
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

All must exit 0; the two refusal commands must exit exactly 6 (the `test` wrapper then returns 0). The
dry-run must print `{dry_run:true,actions:[…]}` and send nothing. **Do not run `system reboot
--yes`.**

## Definition of done

- All 10 tasks done with acceptance demonstrated.
- Every write leaf has a named test; every destructive path asserts exit 6 and zero sends; every
  `--dry-run` asserts zero HTTP requests.
- `system reboot` is `match` for its mocked shape only; the live transcript row stays blocked and is
  restated.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- The PR states: no live destructive action and no reboot were executed; the operator procedure is
  linked and unexecuted.
- No `BLOCKING:` other than the recorded live-reboot item; no `todo!()`; every `OPEN:` closed.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (the destructive gate, the dry-run
renderer, the write-leaf table); parity evidence (row keys + tests + exit-6 matrix + dry-run evidence
+ coverage + count); the live-reboot blocker line; `OPEN:` decisions; or the exact `BLOCKING:` line
and the last green commit SHA.
