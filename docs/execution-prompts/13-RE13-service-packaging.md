> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE13 · User-service packaging and operator install

You are the executing agent for epic **`RE13`** of `sagemcom-cli-rs`. You own `sagemcom-daemon init`,
`install`, `uninstall`, the static LaunchAgent plist and `systemd --user` templates, their goldens, and
`docs/runbooks/daemon-install.md`. Why it matters: packaging is how the operator runs the daemon at
all; `install` must never start a service silently, and the service must be removable without leaving
state behind.

This prompt is 1:1 with `docs/epic-task-sheets/13-RE13-service-packaging.md`: same `RT115`–`RT117`,
same `RFR-n` traces, same gate.

Mandates: strict TDD, tests first; `tdd-rust-writer` for the Rust tasks, `pr-fix-rust-writer` for
fixes; 90/90 line+branch non-zero never excluded; no agent reboots the modem and no agent starts the
service.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §2.2, §3 `RE13`, §4 `RE13` (RT115–RT117), §4.0 (`RFR-71`, `RFR-74`),
   §5.5 (rollout/rollback).
3. `docs/ARCHITECTURE.md` — §8 (deployment, both platforms), §8.3 (permissions), §8.4 (24/7 caveat),
   §9 (ADR-007).
4. `docs/DESIGN.md` — §10.8 (service subcommands), §11.3 (socket discovery).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §6.6 (all three rows), §6.7 (operator condition).
7. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §5, §7 (daemon packaging), §11.
8. `docs/runbooks/release.md`, `docs/runbooks/live-acceptance.md` — read only.
9. Source-oracle files: none; the spec is `DESIGN.md` §10.8 and `ARCHITECTURE.md` §8.
10. Source-oracle tests: none.
11. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`; `CODINGSTANDARDS-SHELL.md` for
    the runbook commands.
12. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`.

## Mission

Deliver, in order:

1. **RT115** — `install`, `uninstall`, and the `init` mode-0644 regression. Trace `RFR-71`.
   Acceptance: temp-home functional tests; the resolver handles `$SAGEMCOM_DATA_DIR` →
   exe-relative → `$XDG_DATA_DIRS`; missing/unreadable/other-platform template and HOME-unset are
   exit 2; no `plist`/`sd-notify`; install never starts; uninstall is idempotent and leaves config
   and logs.
2. **RT116** — template-rendering goldens. Trace `RFR-71`. Acceptance: mac and Linux goldens in the
   gate with the full `CI-AND-RELEASE.md` §7.2/§7.3 key set; a changed path fails;
   `systemd-analyze verify` where available.
3. **RT117** — operator install runbook and record. Traces `RFR-71`, `RFR-74`. Acceptance: exact
   commands for macOS ARM and Linux ARM/x86 (including a local-build path); log/socket paths;
   enable and uninstall/rollback; the operator records date and observed status; nothing left
   running; otherwise the `BLOCKING:` stands.

**Epic exit.** `RE13.P1`: both goldens pass; no `plist`/`sd-notify`; the unit verifies where the tool
exists. `RE13.P2`: the runbook records both platforms; the service is not left running; the operator
record exists or the `BLOCKING:` stands.

**Entry condition.** `RE11.P2`, `RE12.P2` and `RE9.P1` Exit (RT117 inspects the daemon through
`sagemcom daemon status`). For `RE13.P2`, confirm both target machines and the
operator are available; if not, record `BLOCKING: operator install targets unavailable — the macOS ARM
or Linux machine (or the operator) is missing.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT115 → RT117 order; per task the failing test, files, acceptance
  command; the template key table; the platform path table; the `OPEN:` list.
- **Topic branch:** `topic/re13-service-packaging`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** RT115/RT116 `tdd-rust-writer`; RT117 `senior-software-developer`; the
  install execution is the operator's. One writer inside `sagemcom-daemon`.
- **Do not invent APIs.** Mirror `DESIGN.md` §10.8 and `ARCHITECTURE.md` §8: `install`,
  `uninstall`, the full `CI-AND-RELEASE.md` §7.2/§7.3 plist and unit key sets, the paths in
  §8.1/§8.2. The templates are runtime data under `packaging/*.in` (`CI-AND-RELEASE.md` §7.1);
  never `include_str!` them.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report. The
  operator-target item is the carried blocker here.
- **Reboot rule:** nothing in this epic reboots. The service runs the daemon; the daemon's reboot
  policy is RE11's and remains mock-only in tests.
- **No service is started by the agent.** Every test uses a temp home and an injected command
  closure; no test runs `launchctl`, `systemctl`, or `sagemcom-daemon` as a service.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed errors: unknown platform; `init` overwrite refusal; missing/unreadable/other-platform
  template; HOME unset.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
- Pin promotion: no new crate; templates are runtime data.
- TDD placement/naming: functional (`-P functional`) with a temp home and
  `$SAGEMCOM_DATA_DIR`; goldens per platform. Names follow the §6.6 rows
  (`daemon_install_render`, `daemon_uninstall`) plus `daemon_templates_match_the_goldens` and the
  `service_*` unit tests.
- Security: no secret in a template or the runbook; file modes as `ARCHITECTURE.md` §8.3.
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
- **Branch / PR / merge gate** — `topic/re13-service-packaging`, one PR per epic, squash-merge,
  delete the branch; required context `Gate success`.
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

Epic-specific:

```sh
test -f crates/sagemcom-daemon/src/service.rs
test -f packaging/com.mbuckaway.sagemcom-daemon.plist.in
test -f packaging/sagemcom-daemon.service.in
! rg -n 'unwrap\(|expect\(' crates/sagemcom-daemon/src/service.rs
! rg -n 'plist::|sd_notify' crates/sagemcom-daemon/src
rg -q '^## 2\. Install — macOS' docs/runbooks/daemon-install.md
rg -q '^## 3\. Install — Linux' docs/runbooks/daemon-install.md
rg -q '^## 10\. Operator record' docs/runbooks/daemon-install.md
```

All must exit 0; the files must exist; the `rg` checks must find no match and the runbook checks must
find their headings. The `test -f` lines run first because a bare `! rg` on an absent file exits 0.
Record `systemd-analyze verify` availability in the PR.

## Definition of done

- All 3 tasks done with acceptance demonstrated.
- Both §6.6 template rows are `match` with their goldens here; the operator record is either present
  or the `BLOCKING:` stands.
- No `plist`/`sd-notify`; install never starts the service; uninstall leaves config and logs.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- The runbook records both platforms, date and observed status; nothing is left running.
- No `BLOCKING:` beyond the operator-target item; no `todo!()`; every `OPEN:` closed.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (`service::init/install/uninstall`, the
templates, the path resolver); parity evidence (§6.6 rows + goldens + `systemd-analyze` availability +
coverage); the operator record or the blocker line; `OPEN:` decisions.
