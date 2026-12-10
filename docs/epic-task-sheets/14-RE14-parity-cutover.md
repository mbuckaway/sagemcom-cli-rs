# Epic task sheet — RE14 · Fixtures, parity promotion and cutover audit

| Field | Value |
|---|---|
| Epic | `RE14` |
| Phase(s) | `RE14.P1`, `RE14.P2` |
| Milestone | `M9` |
| Size | M (5 tasks) |
| Owner role(s) | `shell-code-writer`; `config-writer`; `tdd-rust-writer`; `senior-software-developer`; operator (captures) |
| Status | `merged (audit NOT GREEN)` |
| Topic branch | `topic/re14-parity-cutover` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE14, §4 RE14, §4.0 (`RFR-72`, `RFR-29`, `RFR-30`); `PARITY.md` §5, §7, §8; `DESIGN.md` §15.5 |

## 1 Objective & outcome

A reviewer can prove every parity row is `match`, `fixed`, or a named exclusion, and can see every
row that is still open. This epic finalizes the fixture manifest and offline verifier, checks the
agent-safe capture harness, labels the three model fixtures, delivers the promotion ledger, and runs
the cutover audit that re-counts 156 oracle rows and 40 daemon rows and runs the "no agent reboot"
grep. The audit reports the blockers; it does not claim a green cutover.

Exact ownership: `fixtures/python-sagemcom-api/manifest.json`, `scripts/fixtures-verify.sh`,
`scripts/parity-tests-verify.sh`, `docs/PARITY-LEDGER.md`, and `docs/REVIEW-FINDINGS.md`.

Non-goals: no new feature code, no live reboot, no row flipped without its gate test in the same PR.
The operator performs any read-only live capture; the live reboot remains operator-only.

## 2 Prerequisites & entry criteria

- `RE1`–`RE13.P1` every feeder green; RT07's manifest/procedure result available. `RE13.P2` (the
  operator install) is a **cutover blocker**, not an entry gate.
- The carried `BLOCKING:` items in `PARITY.md` §7.3 are either closed by evidence or recorded as
  cutover blockers; this epic does not silently close one.
- Scope guards: no fixture from memory; no secret in any fixture or transcript; a synthesized fixture
  never flips a `match` row alone.

## 3 Task breakdown

### RT118 — Fixture manifest and offline verifier [INFRA]

- **Build:** Finalize `fixtures/python-sagemcom-api/manifest.json` (SHA-256, bytes, capture command,
  kind, and an `oracle` boolean per fixture; a `supplemental` map for the two root fixtures) and
  `scripts/fixtures-verify.sh` (verify the 90 rows, the supplemental entries, the `oracle` key and
  the pins against `docs/PINS.md`; add `--selftest`).
- **Dev-steps:**
  - Red: `--selftest` fails before the verifier handles a one-byte change and an extra file.
  - Green: normalize the manifest and extend the verifier.
  - Refactor: one `jq` read of the manifest.
  - Validate: a single-byte change and an extra file both fail.
- **Acceptance:** the verifier re-computes every hash offline and exits 0; a single-byte change and
  an extra file fail it; every row carries `oracle`; the manifest pins equal `docs/PINS.md`;
  `PARITY.md` §8 item 2 is satisfied.
- **RFR-trace:** `RFR-72` — `PARITY.md` §5 procedure; §8 item 2.
- **Agent:** `config-writer` (manifest); `shell-code-writer` (script).

### RT119 — Capture harness [TEST]

- **Build:** Verify the committed agent-safe harness `scripts/capture/live-read.sh` (login, getValue,
  WAN, dry-run reboot) with redaction and the secret-hygiene checklist; the operator-only live reboot
  is a separate script (RT52). No new Python tool.
- **Dev-steps:**
  - Red: the dry-run assertion that no transcript is written and no network call is made.
  - Green: run `--selftest` and the dry-run.
  - Refactor: one redaction function.
  - Validate: a secret-like value is redacted, never written.
- **Acceptance:** a dry-run of the harness exits 0, writes nothing and sends nothing; it redacts a
  value matching the secret regex; every captured file is listed in the manifest (`PARITY.md`
  §5.4–§5.7).
- **RFR-trace:** `RFR-72` — `PARITY.md` §5.2–§5.4.
- **Agent:** `shell-code-writer`.

### RT120 — The three model fixtures [TEST]

- **Build:** Finish the labels for the already-committed `PortMapping` and `SpeedTestResult`
  synthesized fixtures and the live-readonly `WanStatus` capture: `oracle: false` on each and an
  existing parse test named. WanStatus is not synthesized.
- **Dev-steps:**
  - Red: the three parse tests are the assertion (`port_mappings_synthetic_parses`,
    `model_speedtest_synthetic`, `model_wan_status_fixture`).
  - Green: label the manifest entries.
  - Refactor: one manifest entry per fixture.
  - Validate: the ledger shows the three rows did not move.
- **Acceptance:** each fixture parses into its model; the manifest marks it non-oracle; no row is
  promoted to `match` on a synthesized fixture alone (`PARITY.md` §5.6, §7.3).
- **RFR-trace:** `RFR-72`, `RFR-29`, `RFR-30` — §5.6; `PortMapping`, `SpeedTestResult`, `WanStatus`.
- **Agent:** `config-writer`.

### RT121 — Parity promotion ledger [DOC]

- **Build:** `scripts/parity-tests-verify.sh` (the name `CI-AND-RELEASE.md` §4.8 promises) with
  `--check` (every `match`/`fixed` row names a test that exists in its declared profile) and
  `--write` (emit `docs/PARITY-LEDGER.md`: section, row, contract, status, named tests, profile,
  PR); a
  row flips only in the same PR as its test.
- **Dev-steps:**
  - Red: `--check` fails on the ten stale §4.1 names and the stale `login` test.
  - Green: implement the parser and the ledger.
  - Refactor: re-derive from `PARITY.md`, never copy.
  - Validate: every `match` row has a line and a named test; `--write` is reproducible.
- **Acceptance:** every `match`/`fixed` row has a ledger line and a named test in its declared
  profile; no row flips in a different PR; `--check` exits 0 (`PARITY.md` §2.3, §8 item 9).
- **RFR-trace:** `RFR-72` — §8 item 9.
- **Agent:** `senior-software-developer` (review); `shell-code-writer` (script).

### RT122 — Cutover audit [DOC]

- **Build:** Re-count 156 oracle rows and 40 daemon rows, list every `unverified`/`mismatch` row and
  every carried `BLOCKING:` item with its status (including RE13.P2 and the Kani row), run the "no
  agent reboot" sweep, and record the result in `docs/REVIEW-FINDINGS.md`. The audit is green only if
  no blocker is open; otherwise it lists them.
- **Dev-steps:**
  - Red: run the count and the sweep; record the current delta.
  - Green: re-derive the gate totals table.
  - Refactor: one findings row per open blocker.
  - Validate: the sweep finds only mocks, dry-runs and the operator script.
- **Acceptance:** the gate totals table is re-derived; every exclusion is in §7.2; a `grep -R reboot`
  over tests/CI finds only mocks, dry-runs, field names, the production actuator and the operator
  script; the audit is green or lists the named blockers.
- **RFR-trace:** `RFR-72` — §8 items 1–10.
- **Agent:** `senior-software-developer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-29` | RT120 | `PortMapping`, `SpeedTestResult` |
| `RFR-30` | RT120 | `WanStatus` |
| `RFR-72` | RT118, RT119, RT120, RT121, RT122 | `PARITY.md` §5, §8 |

## 4 TDD protocol

The verifier and capture harness are shell tests: assertion first, then the script. The synthesized
fixtures are model parse tests. The ledger and audit are re-derived documents; their "test" is the
count and the grep, both recorded in `REVIEW-FINDINGS.md`.

Fixture sourcing: every oracle fixture is generated by the harness from the pin or copied from the
oracle's MIT test data with a source assertion; every synthesized fixture is labelled. No hand-copied
value.

Negative matrix: a one-byte fixture change fails the verifier; a missing/extra fixture fails; the
harness refuses a secret-like value; a synthesized fixture cannot flip `match`; a skipped test blocks
cutover; `grep reboot` in tests finds only mock/dry-run/operator.

Coverage: unchanged 90/90; this epic adds no production code except the manifest tests.

## 5 CI updates

RT118's `scripts/fixtures-verify.sh` becomes a required step of the `drift` job in `gate.yml` (RT123
adds the job). Until RT123 lands, the script is run in the validation gate. `Gate success` remains the
only required context.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SHELL.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for fixture capture.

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
- **Branch / PR / merge gate** — `topic/re14-parity-cutover`, one PR, squash-merge, delete; required
  context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Shell standards: `set -uo pipefail`, quoted paths, no secret in output, a guard before any network
call. Fixture files are UTF-8 JSON, one object, with no credential material.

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
```

Epic-specific (one `fixtures-verify` run, not two):

```sh
./scripts/fixtures-verify.sh
./scripts/fixtures-verify.sh --selftest
./scripts/capture/live-read.sh --dry-run
./scripts/capture/live-read.sh --selftest
./scripts/parity-tests-verify.sh --check
git -C vendor/python-sagemcom-api rev-parse HEAD   # 3759c4c7c9d17a7d104587655f59173128aa16d1
git -C vendor/saltrouter-cli rev-parse HEAD       # 2a1303c0e5c1b9fd779a87623be5ab954aae6255
! rg -n '#\[ignore\]|autotests *= *false|required-features *=' crates/
```

All must exit 0. The audit additionally runs `grep -R reboot` over `crates/`, `scripts/` and
`.github/` and records every occurrence in `docs/REVIEW-FINDINGS.md`; the only allowed occurrences
are a mock, a `--dry-run`, or the operator script.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `shell-code-writer` | RT118 (script), RT119, RT121 (script) |
| `config-writer` | RT118 (manifest), RT120 |
| `tdd-rust-writer` | RT120 only if a named parse test is genuinely absent |
| `senior-software-developer` | RT121 (review), RT122 |
| operator (human) | performs any read-only live capture; never a reboot |

Sequential-writer rule: RT118's manifest to `config-writer` and its script to `shell-code-writer`;
RT119 after RT118; RT120 after RT118; RT121 and RT122 after RT120 and after the feeder epics' tests
are green. No two writers edit the same manifest.

## 9 PR & merge

- Branch `topic/re14-parity-cutover`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the manifest row count; the verifier output; the harness dry-run
  evidence; the synthesized labels; the ledger delta; the audit counts; every `BLOCKING:` restated.
- Green-check: `Gate success` only.
- A row flips only with its gate test in this PR; the ledger records the PR.

## 10 Deployment steps

No deployment. Artifacts land: the manifest, verifier, harness, synthesized fixtures, ledger, audit.
The repository is cutover-ready only when the audit is green or lists the blockers.

## 11 Exit criteria

`RE14.P1` Exit:

- [x] `fixtures-verify` exits 0 offline, and `--selftest` proves a one-byte change and an extra file
  fail.
- [x] Every committed fixture has a manifest row (including the two `supplemental` root fixtures).
- [x] No secret appears in any fixture or transcript (`gitleaks dir` and the harness redaction).

`RE14.P2` Exit:

- [x] The audit is green **or** lists every named blocker; it does not claim a cutover while REST,
  PortMapping, the live reboot, the operator install or the Kani row remain open.
- [x] Every carried `BLOCKING:` item in `PARITY.md` §7.3 is closed by evidence or recorded as a
  cutover blocker, including RE13.P2 and the Kani row.
- [x] The gate totals table is re-derived, not copied.
- [x] `parity-tests-verify.sh --check` is clean; the "no agent reboot" sweep passes.

Status line: `2026-12-06 — RE14 pending; the oracle gate is closed until the feeder tests are green.`
Status line: `2026-12-10 — RE14 started on topic/re14-parity-cutover; RE13.P1 is merged (b9df370) and RE13.P2 is a cutover blocker. The audit will report the open rows, not a green cutover.`
Status line: `2026-12-10 — RE14 green on its own terms: fixtures-verify 90 + 2 supplemental and its selftest; parity checker 197 rows / 183 match-fixed / 14 unverified / 0 errors; totals re-derived 156 = 138+5+0+13 and 40 = 39+0+0+1; audit NOT GREEN on the five open blockers (REST, PortMapping, live reboot, RE13.P2, Kani); the other five carried items are closed by evidence. No reboot was run.`

## 12 Open questions & risks

**Open questions**

- `CLOSED 2026-12-10: audit artefact location.` The audit lands in `docs/REVIEW-FINDINGS.md`, which
  exists and is indexed (`docs/README.md:27`); no root duplicate is created.
- `CLOSED 2026-12-10: capture harness path.` The committed harness is `scripts/capture/live-read.sh`
  (`--dry-run`, `--selftest`); there is no `tools/` and none is created. `PARITY.md` §5.2/§5.4 point
  at it.

**Risks**

- `R-14` fixture drift — mitigation: SHA-256 manifest + offline verifier; a changed pin is a
  re-baseline.
- `R-8` false green — mitigation: the ledger flips only with the test; the audit re-derives.
- `R-1` an agent reboot — mitigation: the audit's grep; only mocks/dry-runs/operator script allowed.
- `R-17` operator captures — mitigation: read-only captures are agent-safe; the live reboot remains
  operator-only and is recorded as a blocker if absent.
