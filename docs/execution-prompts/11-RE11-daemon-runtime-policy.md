> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE11 · Daemon loop, policy and mocked reboot actuator

You are the executing agent for epic **`RE11`** of `sagemcom-cli-rs`. You own the daemon runtime: the
cycle loop, startup and re-login, WAN-step integration, the pure policy, the reboot actuator, the
cycle functional suite, and the operator checklist. Why it matters: the daemon is the only automatic
rebooter, so the policy and its mock-only test boundary are the product's safety boundary.

This prompt is 1:1 with `docs/epic-task-sheets/11-RE11-daemon-runtime-policy.md`: same `RT101`–`RT107`,
same `RFR-n` traces, same gate.

### The reboot boundary — read this twice

- **You will not reboot the modem.** The actuator calls the API's `reboot` through a **mock** in every
  test. You never run `client.reboot()`, `POST /v1/reboot`, `sagemcom daemon reboot --yes`, or
  `sagemcom system reboot` against a live modem.
- The live daemon acceptance is the operator's, per `docs/runbooks/live-acceptance.md` §7. You write
  the checklist and the refusal guard; you do not execute them.
- Every cycle test counts reboot calls; none executes one.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes; 90/90
line+branch non-zero never excluded.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §1.1, §1.4, §2.2, §3 `RE11`, §4 `RE11` (RT101–RT107), §4.0 (`RFR-7`,
   `RFR-9`, `RFR-67`, `RFR-68`), §5.7 (SLO and defaults).
3. `docs/ARCHITECTURE.md` — §6.3, §7.5, §9 (ADR-004, ADR-006, ADR-009).
4. `docs/DESIGN.md` — §3.4 (concurrency/cancellation), §10.2 (ladder), §10.3 (policy), §10.6
   (startup/auth), §10.7 (shutdown), §15.4 (reboot tests).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §6.2 (5 rows), §6.3 (5 rows), §6.7 (operator condition).
7. `docs/runbooks/live-acceptance.md` — read only.
8. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §4.9, §5, §8.
9. Source-oracle files: none; the spec is `DESIGN.md` §10 and `PARITY.md` §6.2–§6.3.
10. Source-oracle tests: none for this surface.
11. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`; `CODINGSTANDARDS-SHELL.md` for
    RT107.
12. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`.

## Mission

Deliver, in order:

1. **RT101** — startup, login, re-login. Trace `RFR-67`. Acceptance: exit 3 auth / 5 network; re-login
   does not count a failure; three failures exit 3; no password logged; no CLI cache.
2. **RT102** — scheduler, coalescing, signals, shutdown. Trace `RFR-67`. Acceptance: no overlap;
   shutdown within the 8 s deadline; second signal clean.
3. **RT103** — WAN step. Traces `RFR-9`, `RFR-67`. Acceptance: four outcomes; transport error counts;
   unknown path lets sites run.
4. **RT104** — policy. Trace `RFR-68`. Acceptance: §6.3 rows; no reboot while cooling/at cap; window
   pruned to 24 h.
5. **RT105** — actuator. Traces `RFR-68`, `RFR-7`. Acceptance: exactly one mock call at threshold;
   zero on link-down; zero in cooldown; no live connection.
6. **RT106** — cycle functional suite. Trace `RFR-68`. Acceptance: no reboot on link down; one at N;
   none in cooldown; no 13th; no overlap; clean shutdown.
7. **RT107** — operator daemon acceptance procedure. Trace `RFR-68`. Acceptance: operator-only,
   refuses an agent context; pre/post WAN and reboot count; redacted transcript. Operator executes.

**Epic exit.** `RE11.P1`: a functional mock test proves no overlap and clean shutdown; three re-login
failures exit 3; no live modem. `RE11.P2`: every §6.3 row unit-tested; the cycle suite proves one
reboot at N and zero on link-down; Kani nightly only; the operator procedure exists.

**Entry condition.** `RE10.P2` Exit and `RE3`/`RE4` methods green. If `RE10` is not merged, stop with
`BLOCKING: RE10.P2 not green — the ladder decision inputs do not exist.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT101 → RT107 order; per task the failing test, files,
  acceptance command; the cycle scenario matrix; the mock recorder design; the `OPEN:` list.
- **Topic branch:** `topic/re11-daemon-runtime-policy`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** RT101–RT106 `tdd-rust-writer`; RT107 `shell-code-writer`; the live execution
  is the operator's. One writer inside `sagemcom-daemon`.
- **Do not invent APIs.** The contract is `DESIGN.md` §10: the cycle order, the policy inputs, the
  window, the shutdown deadline, the exit codes. The actuator uses the API's existing `reboot`; it
  does not add a transport.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed errors: startup auth → 3, network → 5; the actuator never retries.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
- Pin promotion: no new crate expected; paused time uses the existing test seam.
- TDD placement/naming: functional for the cycle, unit for the policy; names describe the scenario
  (`daemon_no_overlap`, `daemon_reboot_after_threshold`, `daemon_no_reboot_on_link_down`,
  `daemon_cooldown`, `daemon_cap` — the names fixed in `DESIGN.md` §15.4).
- Security: `SecretString`; no password in a log; the in-memory session never touches the CLI cache.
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
- **Branch / PR / merge gate** — `topic/re11-daemon-runtime-policy`, one PR per epic, squash-merge,
  delete the branch; required context `Gate success`.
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
cargo nextest run -P unit --locked --no-fail-fast
cargo nextest run -P functional --locked --no-fail-fast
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
! rg -n 'unwrap\(|expect\(' crates/sagemcom-daemon/src
! rg -n 'TcpListener|TcpStream' crates/sagemcom-daemon/src/policy.rs
```

All must exit 0; the `rg` checks must find no match. The operator checklist's guard is exercised in
the PR (`--help`/`--dry-run` and the `AGENT=1` refusal), and the PR records the guard path and both
exit codes. Do not run any live mode.

## Definition of done

- All 7 tasks done with acceptance demonstrated.
- Every §6.2/§6.3 row the runtime consumes has a named test; reboot calls are counted, never executed.
- The cycle suite proves: zero on link-down, one at N, zero in cooldown, no 13th, no overlap, clean
  shutdown.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- The operator procedure exists, refuses an agent context, and is unexecuted by the agent.
- No `BLOCKING:`/`todo!()`; every `OPEN:` closed with evidence.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (the loop, the policy, the actuator
behind the API trait, the mock recorder); parity evidence (§6.2/§6.3 rows + tests + reboot-call counts
+ coverage); `OPEN:` decisions; or the exact `BLOCKING:` line and the last green commit SHA.
