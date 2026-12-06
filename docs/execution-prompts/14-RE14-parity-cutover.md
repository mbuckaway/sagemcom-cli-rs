> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE14 · Fixtures, parity promotion and cutover audit

You are the executing agent for epic **`RE14`** of `sagemcom-cli-rs`. You own the fixture manifest and
offline verifier, the agent-safe capture harness, the synthesized fixtures for `PortMapping`,
`SpeedTestResult` and `WanStatus`, the parity promotion ledger, and the cutover audit that re-counts
156 oracle rows and 40 daemon rows and runs the "no agent reboot" grep. Why it matters: this epic is
the evidence that the port is done, not merely built.

This prompt is 1:1 with `docs/epic-task-sheets/14-RE14-parity-cutover.md`: same `RT118`–`RT122`, same
`RFR-n` traces, same gate.

Mandates: strict TDD for code, assertions first for scripts and audits; `shell-code-writer` for the
scripts, `tdd-rust-writer` for the Rust fixture tests, `senior-software-developer` for the ledger and
audit; 90/90 line+branch non-zero never excluded; no agent reboots the modem.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §1.4 (the carried blockers), §2.2, §3 `RE14`, §4 `RE14` (RT118–RT122),
   §4.0 (`RFR-29`, `RFR-30`, `RFR-72`), §5.1, §5.4.
3. `docs/ARCHITECTURE.md` — §9 (ADR-009), §10.
4. `docs/DESIGN.md` — §15.5 (fixtures), §15.4 (reboot tests), §17.
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §0.2 (markers), §2.2–§2.3, §3–§4 (the rows), §5.1–§5.7 (fixtures and capture),
   §6 (daemon rows), §7.1–§7.4 (RD, exclusions, blockers, OPEN), §8 (the checklist and totals).
7. `docs/PINS.md` — pins and capture procedure.
8. `docs/CI-AND-RELEASE.md` — §3, §4.6–§4.8 (supply chain, MSRV, drift), §4.9, §5, §11.
9. Source-oracle files (the pin, for fixture provenance):
   - `vendor/python-sagemcom-api/sagemcom_api/client.py`, `models.py`
   - `vendor/python-sagemcom-api/tests/fixtures/` (the source of the committed fixtures)
   - `vendor/saltrouter-cli/src/saltrouter_cli/cli.py`, `output.py`
10. Source-oracle tests:
    - `vendor/python-sagemcom-api/tests/unit/test_client_basic.py`
    - `vendor/python-sagemcom-api/tests/conftest.py`
    - `vendor/saltrouter-cli/tests/test_cli.py`, `tests/conftest.py`
11. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SHELL.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
12. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `docs/runbooks/live-acceptance.md` (read only).

## Mission

Deliver, in order:

1. **RT118** — manifest and offline verifier. Trace `RFR-72`. Acceptance: every hash recomputed
   offline; exit 0; a one-byte change fails; §8 item 2 satisfied.
2. **RT119** — agent-safe capture harness. Trace `RFR-72`. Acceptance: dry-run exits 0, sends nothing;
   refuses a secret-like value; every captured file is in the manifest.
3. **RT120** — synthesized fixtures for the three models. Traces `RFR-72`, `RFR-29`, `RFR-30`.
   Acceptance: each parses; manifest marks non-oracle; no `match` on synthesized alone.
4. **RT121** — promotion ledger. Trace `RFR-72`. Acceptance: every `match` row has a ledger line and a
   named test; no row flips in a different PR; re-derived.
5. **RT122** — cutover audit. Trace `RFR-72`. Acceptance: re-count 156 + 40; zero `unverified`
   outside exclusions; eight blockers closed or restated; `grep reboot` clean; `REVIEW-FINDINGS.md`
   records it.

**Epic exit.** `RE14.P1`: verifier exits 0 offline; every fixture has a manifest row; no secret in a
fixture or transcript. `RE14.P2`: every row is `match`/`fixed`/named exclusion; the eight blockers are
closed or restated; totals re-derived; the no-agent-reboot grep passes.

**Entry condition.** `RE1`–`RE13` every feeder green and RT07's result available. If a feeder epic is not
green, stop with `BLOCKING: feeder epic <REn> not green — its parity rows cannot be promoted.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT118 → RT122 order; per task the failing assertion, files,
  acceptance command; the manifest schema; the synthesized-shape table; the audit checklist; the
  `OPEN:` list.
- **Topic branch:** `topic/re14-parity-cutover`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** RT118/RT119 `shell-code-writer`; RT120 `tdd-rust-writer`; RT121/RT122
  `senior-software-developer`. No two writers edit the same manifest.
- **Do not invent fixtures.** A fixture comes from the pin, the MIT test data with a source
  assertion, or a synthesized documented shape labelled `oracle: false`. Never from memory.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report. The
  eight carried blockers are restated verbatim, not paraphrased away.
- **Reboot rule:** the audit greps for `reboot`; the only allowed occurrences are a mock, a
  `--dry-run`, or the operator script. Do not execute any reboot to "prove" a row.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Shell: `set -eu`, quoted paths, no secret in output, a refusal guard before any network call.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
- Pin promotion: no new production dependency; a fixture-tool dependency is exact-pinned and
  `cargo deny`-clean.
- TDD placement/naming: parse tests for the synthesized fixtures; shell assertions for the verifier and
  harness. The audit is a document whose checks are commands.
- Security: no credential material in a fixture, manifest, transcript or ledger; gitleaks runs first.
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
- **Branch / PR / merge gate** — `topic/re14-parity-cutover`, one PR per epic, squash-merge, delete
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
cargo nextest run -P unit --locked --no-fail-fast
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
./scripts/fixtures-verify.sh
python tools/capture/api_cases.py --dry-run
git -C vendor/python-sagemcom-api rev-parse HEAD   # 3759c4c7c9d17a7d104587655f59173128aa16d1
git -C vendor/saltrouter-cli rev-parse HEAD       # 2a1303c0e5c1b9fd779a87623be5ab954aae6255
```

All must exit 0. The audit additionally runs `grep -R reboot` over tests and CI and records every
occurrence; only a mock, a `--dry-run`, or the operator script is allowed. Do not execute a reboot.

## Definition of done

- All 5 tasks done with acceptance demonstrated.
- Every committed fixture has a manifest row; every synthesized fixture is marked `oracle: false`.
- Every parity row is `match`, `fixed`, or a §7.2 exclusion; the ledger maps each `match` to its test
  and PR.
- The eight carried `BLOCKING:` items are each closed by evidence or restated as cutover blockers.
- The gate totals table is re-derived (156 oracle + 40 daemon), not copied.
- `Gate success` green (only required context).
- `REVIEW-FINDINGS.md` records the audit, including the no-agent-reboot grep.
- No `todo!()`; every `OPEN:` closed with evidence.

## Finish

Hand back: branch + PR link; pinned toolchain; the manifest schema and verifier output; the harness
dry-run evidence; the synthesized labels; the ledger delta; the audit counts and blocker status; the
no-agent-reboot grep result; `OPEN:` decisions; or the exact `BLOCKING:` line and the last green
commit SHA.
