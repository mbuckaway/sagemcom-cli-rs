# Epic task sheet — RE13 · User-service packaging and operator install

| Field | Value |
|---|---|
| Epic | `RE13` |
| Phase(s) | `RE13.P1`, `RE13.P2` |
| Milestone | `M8` |
| Size | S (3 tasks) |
| Owner role(s) | `tdd-rust-writer`; `senior-software-developer` (RT117); operator |
| Status | `pending` |
| Topic branch | `topic/re13-service-packaging` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE13, §4 RE13, §4.0 (`RFR-71`, `RFR-74`); `PARITY.md` §6.6, §6.7; `DESIGN.md` §10.8; `ARCHITECTURE.md` §8 |

## 1 Objective & outcome

An operator can install, inspect and remove the daemon as a user service on macOS ARM and Linux ARM/x86:
`init` writes a commented `daemon.toml`, `install` renders a LaunchAgent plist or a `systemd --user`
unit and prints the enable command without starting the service, and `uninstall` stops and removes the
unit/plist while leaving config and logs. The operator then records the install on both platforms.

Exact ownership: `crates/sagemcom-daemon/src/service.rs`, the static plist/systemd templates, and
`docs/runbooks/daemon-install.md`.

Non-goals: no root service by default (ADR-007), no `plist` crate, no `sd-notify`, no service start
by the agent, no 24/7 claim.

## 2 Prerequisites & entry criteria

- `RE11.P2` Exit, `RE12.P2` Exit and `RE9.P1` Exit (the daemon runs, is driveable, and the CLI
  daemon group exists — RT117's `sagemcom daemon status` is RE9's surface).
- `RE13.P2` entry: target machines available (macOS ARM; Linux ARM/x86) and the operator available.
  If they are not, RT117 records the `BLOCKING:` and the epic stops before claiming the acceptance.
- Scope guards: no root, no `sudo`, no service left running after the operator test; the rendered unit
  is a static template with substituted paths, not a generated dependency.

## 3 Task breakdown

### RT115 — `init`, `install`, `uninstall` [PORT]

- **Build:** The three subcommands; `install` renders a static LaunchAgent plist (macOS ARM) or a
  `systemd --user` unit (Linux), writes it, prints the enable command, and never starts the service;
  `uninstall` stops and removes the unit/plist, leaving config and logs.
- **Dev-steps:**
  - Red: one functional test per subcommand with a temp home.
  - Green: implement the three.
  - Refactor: one path resolver per platform.
  - Validate: `init` refuses to overwrite without `--force`.
- **Acceptance:** each subcommand has a functional test with a temp home; `init` refuses to overwrite
  without `--force`; no `plist` crate and no `sd-notify` are used (`DESIGN.md` §10.8, §8).
- **RFR-trace:** `RFR-71` — §6.6 `init`, `install`, `uninstall`.
- **Agent:** `tdd-rust-writer`.

### RT116 — Template-rendering suite [TEST]

- **Build:** Golden-test both rendered templates with substituted paths and assert the keys
  (`RunAtLoad`, `KeepAlive`, `Umask`, `ProgramArguments`; `Restart=on-failure`, `TimeoutStopSec=10`,
  `Type=simple`).
- **Dev-steps:**
  - Red: mac and Linux goldens as failing tests.
  - Green: wire the goldens to RT115's renderer.
  - Refactor: one substitution table.
  - Validate: a changed path fails the golden.
- **Acceptance:** mac and Linux goldens are in the gate; a changed path fails the golden; the unit
  passes `systemd-analyze verify` where available (`ARCHITECTURE.md` §8).
- **RFR-trace:** `RFR-71` — §6.6 install row.
- **Agent:** `tdd-rust-writer`.

### RT117 — Operator install runbook and record [DOC]

- **Build:** `docs/runbooks/daemon-install.md` with the exact commands for macOS ARM and Linux
  ARM/x86, the log/socket paths, the enable command, and the uninstall/rollback path; record the
  operator's execution.
- **Dev-steps:**
  - Red: follow the draft on a temp home; record where it fails.
  - Green: write the commands that work.
  - Refactor: one command block per platform.
  - Validate: nothing is left running after the test.
- **Acceptance:** the operator installs, inspects with `sagemcom daemon status`, stops and uninstalls
  on both platforms; the record names the date and the observed status; nothing is left running
  (`PARITY.md` §6.7).
- **RFR-trace:** `RFR-71`, `RFR-74` — §6.6 rows; the runbook set.
- **Agent:** `senior-software-developer` (operator executes).

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-71` | RT115, RT116, RT117 | §6.6 all three rows |
| `RFR-74` | RT117 | `docs/runbooks/` |

## 4 TDD protocol

Functional tests (`-P functional`) own the three subcommands with a temp home; golden files own the two
templates. No test starts a service; `systemd-analyze verify` runs only where the tool exists and is
recorded as available/unavailable.

Fixture sourcing: the templates are static files in the crate; the goldens are the rendered outputs
with a fixed temp path. The plist/systemd keys are asserted individually.

Negative matrix: `init` existing file without `--force`; unknown platform; a changed path fails the
golden; uninstall leaves config/logs; install never starts the service; no `plist`/`sd-notify`.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded.

## 5 CI updates

No new workflow or context. The `functional` profile grows; the release gate runs it locally. Golden
files are committed. `Gate success` remains the only required context.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; `CODINGSTANDARDS-SHELL.md` for the runbook's commands.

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
- **Branch / PR / merge gate** — `topic/re13-service-packaging`, one PR, squash-merge, delete;
  required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: unchanged. Error types: unknown platform is a typed error; `init` overwrite is a typed
refusal. Async boundary: the subcommands are synchronous file writes; no service start. Pin promotion:
no new crate; static templates only.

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

Epic-specific:

```sh
test -f crates/sagemcom-daemon/src/service.rs
! rg -n 'unwrap\(|expect\(' crates/sagemcom-daemon/src/service.rs
! rg -n 'plist::|sd_notify' crates/sagemcom-daemon/src
test -f docs/runbooks/daemon-install.md
```

All must exit 0; both files must exist; the two `rg` checks must find no match. The bare `! rg` on
`service.rs` alone cannot fail when the file is absent, which is why `test -f` runs first.
`systemd-analyze verify` is run where available and the PR records whether it was available.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT115, RT116 |
| `senior-software-developer` | RT117 (writes the runbook) |
| operator (human) | installs/starts/stops/uninstalls on both platforms; no agent does |

Sequential-writer rule: one writer inside `sagemcom-daemon` for RT115 → RT116; RT117 is a disjoint doc
and may run in parallel once the templates are stable.

## 9 PR & merge

- Branch `topic/re13-service-packaging`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the two goldens; the `systemd-analyze` availability; the operator
  record (or the `BLOCKING:`); the statement that no service was left running; coverage and test
  count; every `OPEN:`.
- Green-check: `Gate success` only.

## 10 Deployment steps

The operator installs after merge, following `docs/runbooks/daemon-install.md`. Repository artifacts
land: `service.rs`, templates, goldens, the runbook. `install` never starts the service; the operator
runs the enable command.

## 11 Exit criteria

`RE13.P1` Exit:

- [ ] Template-rendering tests pass on both platforms (golden files).
- [ ] No `plist` crate, no `sd-notify`.
- [ ] The rendered unit passes `systemd-analyze verify` where available.

`RE13.P2` Exit:

- [ ] `docs/runbooks/daemon-install.md` records both platforms.
- [ ] The service is not left running after the test.
- [ ] `PARITY.md` §6.7 operator condition is checked.

Status line: `2026-12-06 — RE13 pending; the operator install is M8 evidence.`

## 12 Open questions & risks

**Open questions**

- `OPEN: LaunchAgent label and plist path — ARCHITECTURE.md §8.1 names
  com.mbuckaway.sagemcom-daemon.plist under ~/Library/LaunchAgents; the plan's RT115 does not restate
  it — options: use the architecture label verbatim, or a repo-versioned label — evidence:
  ARCHITECTURE.md §8.1.` Fallback: the label and path from §8.1; record the choice.
- `OPEN: macOS install artifact — CI-AND-RELEASE.md §6.3/§7 describes a .pkg while DESIGN.md §10.8
  has the install subcommand writing a plist; the plan's RT115 only requires the plist — options:
  plist only in this epic, pkg in RE15 — evidence: DESIGN.md §10.8, CI-AND-RELEASE.md §6.3.`
  Fallback: plist only; the pkg is a release artifact in RT124; record the split.

**Risks**

- `R-13` the service stops at logout — mitigation: documented; `loginctl enable-linger` on Linux; root
  service is the documented opt-in.
- `R-15` macOS/Linux divergence — mitigation: goldens for both templates; the operator install covers
  both.
- `R-17` operator availability — mitigation: RT117 records the `BLOCKING:`; the rendered goldens are
  the agent's deliverable.
- `R-11` a secret in the template — mitigation: `init` writes no secret; the install record is
  redacted.
