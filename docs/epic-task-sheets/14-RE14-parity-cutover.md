# Epic task sheet — RE14 · Fixtures, parity promotion and cutover audit

| Field | Value |
|---|---|
| Epic | `RE14` |
| Phase(s) | `RE14.P1`, `RE14.P2` |
| Milestone | `M9` |
| Size | M (5 tasks) |
| Owner role(s) | `shell-code-writer`; `tdd-rust-writer`; `senior-software-developer`; operator (captures) |
| Status | `pending` |
| Topic branch | `topic/re14-parity-cutover` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE14, §4 RE14, §4.0 (`RFR-72`, `RFR-29`, `RFR-30`); `PARITY.md` §5, §7, §8; `DESIGN.md` §15.5 |

## 1 Objective & outcome

A reviewer can prove every parity row is `match`, `fixed`, or a named exclusion. This epic finalizes
the fixture manifest and offline verifier, the agent-safe capture harness, the synthesized fixtures
for the three unsupported models, the promotion ledger, and the cutover audit that re-counts 156 oracle
rows and 40 daemon rows and runs the "no agent reboot" grep.

Exact ownership: `fixtures/python-sagemcom-api/manifest.json`, `scripts/fixtures-verify.sh`,
`tools/capture/` scripts, the synthesized fixtures, the promotion ledger, and `REVIEW-FINDINGS.md`.

Non-goals: no new feature code, no live reboot, no row flipped without its gate test in the same PR.
The operator performs any read-only live capture; the live reboot remains operator-only.

## 2 Prerequisites & entry criteria

- `RE1`–`RE13` every feeder green; RT07's manifest/procedure result available.
- The eight carried `BLOCKING:` items are either closed by evidence or recorded as cutover blockers;
  this epic does not silently close one.
- Scope guards: no fixture from memory; no secret in any fixture or transcript; a synthesized fixture
  never flips a `match` row alone.

## 3 Task breakdown

### RT118 — Fixture manifest and offline verifier [INFRA]

- **Build:** Finalize `fixtures/python-sagemcom-api/manifest.json` (SHA-256, capture command, pin,
  kind per fixture) and `scripts/fixtures-verify.sh`; include the synthesized fixtures with
  `oracle: false`.
- **Dev-steps:**
  - Red: write the verifier's failing expectation for a missing row.
  - Green: generate the manifest from the committed files.
  - Refactor: fail on missing, extra, or changed files.
  - Validate: a single-byte change fails it.
- **Acceptance:** the verifier re-computes every hash offline and exits 0; a single-byte change fails
  it; `PARITY.md` §8 item 2 is satisfied.
- **RFR-trace:** `RFR-72` — `PARITY.md` §5 procedure; §8 item 2.
- **Agent:** `shell-code-writer`.

### RT119 — Capture harness [TEST]

- **Build:** Finalize the agent-safe capture script (login, getValue, WAN, dry-run reboot) with
  redaction and the secret-hygiene checklist; the operator-only live reboot is a separate script
  (RT52).
- **Dev-steps:**
  - Red: the dry-run test that asserts zero network calls.
  - Green: implement the captures and redaction.
  - Refactor: one redaction function shared with the fixture writer.
  - Validate: it refuses to write a value matching the secret regex.
- **Acceptance:** a dry-run of the harness exits 0 and sends nothing; it refuses to write a value
  matching the secret regex; every captured file is listed in the manifest (`PARITY.md`
  §5.4–§5.7).
- **RFR-trace:** `RFR-72` — `PARITY.md` §5.2–§5.4.
- **Agent:** `shell-code-writer`.

### RT120 — Synthesized fixtures for the three unsupported models [TEST]

- **Build:** Add PortMapping, SpeedTestResult and WanStatus fixtures derived from the oracle shapes,
  labelled `oracle: false`, with a manifest row and a test that parses them.
- **Dev-steps:**
  - Red: one parse test per fixture.
  - Green: write the fixtures from the documented shapes.
  - Refactor: one manifest entry per fixture.
  - Validate: the manifest marks each non-oracle.
- **Acceptance:** each fixture parses into its model; the manifest marks it non-oracle; no row is
  promoted to `match` on a synthesized fixture alone (`PARITY.md` §5.6, §7.3).
- **RFR-trace:** `RFR-72`, `RFR-29`, `RFR-30` — §5.6; `PortMapping`, `SpeedTestResult`, `WanStatus`.
- **Agent:** `tdd-rust-writer`.

### RT121 — Parity promotion ledger [DOC]

- **Build:** A ledger mapping each parity row to its gate test and the PR that flipped it; a row flips
  only in the same PR as its test.
- **Dev-steps:**
  - Red: list the rows still `unverified`.
  - Green: add a ledger line per flipped row.
  - Refactor: re-derive from `PARITY.md`, never copy.
  - Validate: every `match` row has a line and a named test.
- **Acceptance:** every `match` row has a ledger line and a named test; no row flips in a different
  PR; the ledger is re-derived from `PARITY.md` (`PARITY.md` §2.3, §8 item 9).
- **RFR-trace:** `RFR-72` — §8 item 9.
- **Agent:** `senior-software-developer`.

### RT122 — Cutover audit [DOC]

- **Build:** Re-count 156 oracle rows and 40 daemon rows, verify zero `unverified`/`mismatch` outside
  named exclusions, close or restate the eight carried `BLOCKING:` items, run the "no agent reboot"
  grep, and record the result in `REVIEW-FINDINGS.md`.
- **Dev-steps:**
  - Red: run the count and the grep; record the current delta.
  - Green: re-derive the gate totals table.
  - Refactor: one findings row per open blocker.
  - Validate: the grep finds only mocks, dry-runs and the operator script.
- **Acceptance:** the gate totals table is re-derived; every exclusion is in §7.2; a `grep -R reboot`
  over tests/CI finds only mocks, dry-runs and the operator script; the audit is green or lists the
  blockers.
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

Shell standards: `set -eu`, quoted paths, no secret in output, a refusal guard before any network call.
Fixture files are UTF-8 JSON, one object, with no credential material.

## 7 Validation required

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

All must exit 0. The audit additionally runs `grep -R reboot` over tests/CI and records every
occurrence in `REVIEW-FINDINGS.md`; the only allowed occurrences are a mock, a `--dry-run`, or the
operator script.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `shell-code-writer` | RT118, RT119 |
| `tdd-rust-writer` | RT120 |
| `senior-software-developer` | RT121, RT122 |
| operator (human) | performs any read-only live capture; never a reboot |

Sequential-writer rule: RT118 → RT119 (harness depends on the manifest); RT120 after RT118; RT121 and
RT122 after RT120 and after the feeder epics' tests are green. No two writers edit the same manifest.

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

- [ ] `fixtures-verify` exits 0 with no network.
- [ ] Every committed fixture has a manifest row.
- [ ] No secret appears in any fixture or transcript.

`RE14.P2` Exit:

- [ ] Every row reads `match`, `fixed`, or a §7.2 exclusion.
- [ ] The eight carried `BLOCKING:` items are each closed by evidence or recorded as cutover blockers.
- [ ] The gate totals table is re-derived, not copied.
- [ ] The "no agent reboot" grep passes.

Status line: `2026-12-06 — RE14 pending; the oracle gate is closed until the feeder tests are green.`

## 12 Open questions & risks

**Open questions**

- `OPEN: audit artefact location — PROJECTPLAN §4 RT122 names REVIEW-FINDINGS.md but the repo has no
  such file today — options: create it at the repo root next to the standards, or under docs/ —
  evidence: RT122, docs/README.md (Phase 2 list).` Fallback: repo root `REVIEW-FINDINGS.md`, matching
  the plan's name; record the choice.
- `OPEN: capture harness path — PARITY.md §5.2 names tools/capture/; RT07/RT119 do not restate a path —
  options: tools/capture/api_cases.py per §5.2, or scripts/capture/ — evidence: PARITY.md §5.2,
  §5.3.` Fallback: `tools/capture/` as §5.2 names; record the choice and update the plan reference if
  needed.

**Risks**

- `R-14` fixture drift — mitigation: SHA-256 manifest + offline verifier; a changed pin is a
  re-baseline.
- `R-8` false green — mitigation: the ledger flips only with the test; the audit re-derives.
- `R-1` an agent reboot — mitigation: the audit's grep; only mocks/dry-runs/operator script allowed.
- `R-17` operator captures — mitigation: read-only captures are agent-safe; the live reboot remains
  operator-only and is recorded as a blocker if absent.
