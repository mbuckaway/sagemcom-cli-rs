> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE10 · Daemon config, probes and the pure ladder decision

You are the executing agent for epic **`RE10`** of `sagemcom-cli-rs`. You own the daemon's strict
`daemon.toml`, the secret loader, the local-link/TCP/site probes, and the pure `decide` function that
implements ladder rules 1–6 (policy rules 7–9 are RE11). Why it matters: `decide` is the only place
that can guarantee a local link fault never reboots the modem; the probes feed it, and the policy in
RE11 acts on it.

This prompt is 1:1 with `docs/epic-task-sheets/10-RE10-daemon-ladder-inputs.md`: same `RT95`–`RT100`,
same `RFR-n` traces, same gate.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes; 90/90
line+branch non-zero never excluded; no agent reboots the modem — there is no reboot call in this
epic at all.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §2.2, §3 `RE10`, §4 `RE10` (RT95–RT100), §4.0 (`RFR-66`, `RFR-67`), §5.7
   (daemon defaults and SLO).
3. `docs/ARCHITECTURE.md` — §6.3, §7.5 (daemon cycle), §9 (ADR-006, ADR-007), §2 (C5–C7).
4. `docs/DESIGN.md` — §10.1 (config), §10.2 (ladder), §10.3 (policy boundary), §10.4 (local link),
   §10.5 (probes), §10.8 (`init`), §15.2 (Kani).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §6.1 (13 rows), §6.2 (5 rows), §6.7 (verification matrix).
7. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §4.9, §5, §11.
8. Source-oracle files: none. The daemon is a self-spec surface; the spec citations are `DESIGN.md`
   §10 and `PARITY.md` §6.1–§6.2.
9. Source-oracle tests: none for this surface.
10. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
11. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`.

## Mission

Deliver, in order:

1. **RT95** — `daemon.toml` schema and validation. Trace `RFR-66`. Acceptance: 13 rows tested;
   non-positive values fail; port range; missing host points at `init`.
2. **RT96** — secret loading and `init`. Trace `RFR-66`. Acceptance: missing secret exits 3; never in
   `Debug`/logs; `init` writes no secret, refuses overwrite without `--force`.
3. **RT97** — local-link and TCP probes. Trace `RFR-67`. Acceptance: loopback/link-local/down/valid
   table; TCP timeout does not panic.
4. **RT98** — site probes. Trace `RFR-67`. Acceptance: one success among failures; all-fail; captive
   portal 200; shared probe client.
5. **RT99** — pure `decide`. Trace `RFR-67`. Acceptance: one test per rule/§6.2 row; clock-free; WAN
   input comes from `get_wan_status`.
6. **RT100** — config/probe/ladder suite. Traces `RFR-66`, `RFR-67`. Acceptance: all §6.1–§6.2 rows
   tested; no live network; Kani nightly only.

**Epic exit.** `RE10.P1`: every §6.1 row unit-tested; every probe tested without a live network; a
missing password exits 3. `RE10.P2`: each §6.2 row unit-tested; `decide` is clock-free; `POST
/v1/check` can call it without a modem.

**Entry condition.** `RE0.P1` Exit. If `docs/spikes/00-index.md` is incomplete, stop with
`BLOCKING: Phase-0 spike record incomplete — record the missing probe or obtain the decision.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT95 → RT100 order; per task the failing test, files, acceptance
  command; the config default table; the decision matrix; the `OPEN:` list.
- **Topic branch:** `topic/re10-daemon-ladder-inputs`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** all `tdd-rust-writer`; serial inside `sagemcom-daemon`; RT95 → RT96, RT97 →
  RT98 → RT99, RT100 last.
- **Do not invent APIs.** The contract is `DESIGN.md` §10: field names, defaults, ranges, the link
  predicate, the site success rule, and the pure decision inputs. Do not add a field the spec does
  not name.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report.
- **Reboot rule:** `decide` returns a decision; it never calls `reboot`. The actuator is RE11 and is
  mock-only. No test opens a live modem.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed errors carry the field name; missing secret → exit 3.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL; no
  ICMP crate (ICMP is a named exclusion, ADR-006).
- Pin promotion: `secrecy` for the secret; `reqwest`/`tokio` already present; any interface-listing
  crate is exact-pinned and `cargo deny`-clean.
- TDD placement/naming: unit for config/predicate/decide; integration for the site probe against a
  local server; no real network.
- Security: `SecretString`; `expose_secret()` only at the login call site; no secret in a log.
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
- **Branch / PR / merge gate** — `topic/re10-daemon-ladder-inputs`, one PR per epic, squash-merge,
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

All must exit 0; the three `rg` checks must find no match.

## Definition of done

- All 6 tasks done with acceptance demonstrated.
- Every §6.1 and §6.2 row has a named unit/integration test; the decision matrix is in the PR body.
- No live network in any test; no ICMP; no reboot call.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- Kani's `config::validate` harness is added to the nightly lane, not the merge gate.
- No `BLOCKING:`/`todo!()`; every `OPEN:` closed with evidence.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (`DaemonConfig`, `load_secret`, the
three probes, `decide`); parity evidence (§6.1/§6.2 rows + tests + coverage + count); `OPEN:`
decisions; or the exact `BLOCKING:` line and the last green commit SHA.
