# Epic task sheet — RE15 · Full CI gate, release pipeline and documentation set

| Field | Value |
|---|---|
| Epic | `RE15` |
| Phase(s) | `RE15.P1`, `RE15.P2` |
| Milestone | `M10` |
| Size | M (4 tasks) |
| Owner role(s) | `config-writer`; `senior-software-developer` |
| Status | `pending` |
| Topic branch | `topic/re15-release-and-docs` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE15, §4 RE15, §4.0 (`RFR-73`, `RFR-74`); `CI-AND-RELEASE.md` §3–§11; `doc-contracts.md` §5–§7 |

## 1 Objective & outcome

A maintainer can ship a green-gated release with complete docs. This epic completes `gate.yml` with the
remaining jobs and the aggregator, adds the tag-driven `release.yml` with the integrity and round-trip
proof, reconciles `CI-AND-RELEASE.md` and the runbooks with the real workflows, and updates the README,
the 16 epic sheets, the 16 execution prompts and the ID-integrity row in `REVIEW-FINDINGS.md`.

Exact ownership: `.github/workflows/{gate,kani,release}.yml`, `scripts/validate-rust.sh` if it does not
exist, `CI-AND-RELEASE.md`, `runbooks/`, `README.md`, `docs/epic-task-sheets/`,
`docs/execution-prompts/`, `REVIEW-FINDINGS.md`.

Non-goals: no feature code, no test weakening, no tag pushed by an agent, no live reboot. The release
run is a dry run on a pre-release tag; the live acceptance is the operator's.

## 2 Prerequisites & entry criteria

- `RE14.P2` Exit and `RE15.P1` Exit for P2.
- The gate's required context is exactly `Gate success` (`CI-AND-RELEASE.md` §5); no second context is
  added.
- Scope guards: no trigger-level `paths:` filter; the aggregator fails on `skipped`/`cancelled`; no doc
  states a not-yet-built guard as a fact.

## 3 Task breakdown

### RT123 — Full CI gate [INFRA]

- **Build:** Add the remaining jobs (`gitleaks`, `cargo deny`, `cargo machete`, MSRV, coverage with a
  non-zero count) and an `if: always()` aggregator that fails when the path filter fired and the heavy
  job was skipped; ban trigger-level `paths:`.
- **Dev-steps:**
  - Red: push a branch with a failing test; observe the gate fail.
  - Green: add the jobs and the aggregator.
  - Refactor: one whitelist check for every needed job.
  - Validate: a skipped heavy job fails the aggregator.
- **Acceptance:** a failing test fails the gate; a skipped heavy job fails the aggregator; the required
  contexts match `CI-AND-RELEASE.md`; coverage below 90/90 fails (`doc-contracts.md` §5).
- **RFR-trace:** `RFR-73` — `CI-AND-RELEASE.md` contract.
- **Agent:** `config-writer`.

### RT124 — Release pipeline [INFRA]

- **Build:** The tag-driven workflow with tag == workspace version, tag ancestor of `main`, a pinned
  glibc build with a `GLIBC <=` assert, `SHA256SUMS` + minisign, and a round-trip re-download/verify
  job.
- **Dev-steps:**
  - Red: a dry run on a pre-release tag; record the failing guard first.
  - Green: add the workflow jobs.
  - Refactor: one version source for every job.
  - Validate: a tag that is not an ancestor of `main` fails.
- **Acceptance:** a dry run on a pre-release tag passes; a tag that is not an ancestor of `main`
  fails; the round-trip job verifies the published artifact (`doc-contracts.md` §5).
- **RFR-trace:** `RFR-73` — `CI-AND-RELEASE.md` §6.
- **Agent:** `config-writer`.

### RT125 — `CI-AND-RELEASE.md` and runbooks [DOC]

- **Build:** Write (or reconcile, if the Phase 2/3 draft exists) the gate and release doc from the
  workflows, the porting/daemon runbooks, and the operator reboot/install procedures index.
- **Dev-steps:**
  - Red: diff the doc against the workflow jobs; list every mismatch.
  - Green: fix the doc (or the workflow) so every job is described.
  - Refactor: one command block per job, copied from the workflow.
  - Validate: every doc link resolves.
- **Acceptance:** every workflow job is described; a not-yet-built guard is marked planned, never
  stated as present; the failure table and release checklist are complete (`doc-contracts.md` §5–§7).
- **RFR-trace:** `RFR-74` — `docs/README.md`; doc-contracts §1–§7.
- **Agent:** `senior-software-developer`.

### RT126 — README, epic sheets and execution prompts [DOC]

- **Build:** Update the README (install, usage, platform support, daemon caveat), produce one
  12-section sheet and one execution prompt per epic using the frozen IDs, and record the ID-integrity
  check in `REVIEW-FINDINGS.md`.
- **Dev-steps:**
  - Red: run the ID-integrity check; list missing/gap ids.
  - Green: write the README, sheets and prompts.
  - Refactor: one index (`docs/00-README.md`) with the sheet/prompt table.
  - Validate: every command in the README runs.
- **Acceptance:** every epic has a sheet and a prompt that cite this plan's IDs without renumbering;
  the README commands run; the ID-integrity row is green (`id-namespaces.md`; `epic-prompt-contract.md`).
- **RFR-trace:** `RFR-74` — repository documentation.
- **Agent:** `senior-software-developer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-73` | RT123, RT124 | `CI-AND-RELEASE.md` contract |
| `RFR-74` | RT125, RT126 | `docs/README.md`; doc-contracts §1–§7 |

## 4 TDD protocol

CI work is test-first at the workflow level: write the failing check (a broken test, a skipped job, a
non-ancestor tag), then make the workflow fail correctly, then make it pass. Docs are checked by link
resolution and command execution, not by opinion.

Negative matrix: deliberately failing test; skipped heavy job; coverage below 90/90; tag not an
ancestor; tag != workspace version; a doc link that does not resolve; a not-yet-built guard stated as
present.

Coverage: the gate itself enforces 90/90; this epic does not lower it. `scripts/validate-rust.sh`, if
present, must not add or omit a step relative to `CI-AND-RELEASE.md` §4.

## 5 CI updates

- `gate.yml` gains `secret-scan`, `supply-chain`, `msrv`, `drift` (and `docs` if not already present)
  alongside `lint`, `unit`, `coverage`, and the existing `gate-success` aggregator.
- `kani.yml` is the scheduled lane (weekly); it is not a required context.
- `release.yml` is tag-driven; no required context.
- Required contexts: exactly **`Gate success`**.

## 6 Coding standards

Read `CI-AND-RELEASE.md` §1–§11, `CODINGSTANDARDS-RUST.md` (supply-chain block),
`CODINGSTANDARDS-SHELL.md` for scripts, `CODINGSTANDARDS-SIMPLELANG.md` for the docs.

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
- **Branch / PR / merge gate** — `topic/re15-release-and-docs`, one PR, squash-merge, delete; required
  context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Workflow rules: runner labels from `CI-AND-RELEASE.md` §2.2; exact action pins; no `paths:` at trigger
level; the aggregator whitelists every needed job; a skipped job is a failure.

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
./scripts/parity-tests-verify.sh
```

`./scripts/parity-tests-verify.sh` is run from the first commit that creates it (see the `OPEN:` in
§12); until it exists, omit that line from the gate and record why in the PR body.

Epic-specific:

```sh
! rg -n '^\s*paths:|paths-ignore:' .github/workflows/gate.yml
rg -n '^  [a-z0-9-]+:$' .github/workflows/gate.yml
test -f docs/00-README.md
test -f docs/epic-task-sheets/00-RE0-walking-skeleton.md
test -f docs/execution-prompts/00-RE0-walking-skeleton.md
```

All must exit 0; the `paths:` check must find no match; the job list is reviewed against
`CI-AND-RELEASE.md` §3. The release dry run is performed on a pre-release tag and recorded in
`REVIEW-FINDINGS.md`; no release tag is pushed by an agent.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `config-writer` | RT123, RT124 |
| `senior-software-developer` | RT125, RT126 |

Sequential-writer rule: RT123 → RT124 (the gate before the release); RT125 after RT124 (document what
exists); RT126 after RT125 and after every epic's sheet/prompt exists. No two writers edit the same
workflow file.

## 9 PR & merge

- Branch `topic/re15-release-and-docs`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the job inventory; the required context `Gate success`; the release
  dry-run evidence (tag, result); the doc link check; the ID-integrity row; every `OPEN:`.
- Green-check: `Gate success` only.
- No tag is pushed from the PR; the dry run uses a pre-release tag on a scratch ref, recorded.

## 10 Deployment steps

RT124's release workflow deploys a tag-driven artifact (macOS `.pkg`, Linux `.deb`, `SHA256SUMS`,
minisign). The dry run is on a pre-release tag. The operator's live acceptance is separate
(`runbooks/live-acceptance.md`) and is not run by this epic.

## 11 Exit criteria

`RE15.P1` Exit:

- [ ] A deliberately failing test fails the gate.
- [ ] A skipped heavy job fails the aggregator.
- [ ] The required contexts match `CI-AND-RELEASE.md`.

`RE15.P2` Exit:

- [ ] A dry-run release on a pre-release tag passes every job.
- [ ] Every doc link resolves.
- [ ] The `REVIEW-FINDINGS.md` ID-integrity row is green.
- [ ] No doc states a not-yet-built guard as a fact.

Status line: `2026-12-06 — RE15 pending; the gate exists in skeleton form; the release workflow does not.`

## 12 Open questions & risks

**Open questions**

- `OPEN: parity-tests-verify.sh owner — CI-AND-RELEASE.md §4.8 names scripts/parity-tests-verify.sh as
  a drift gate, but PROJECTPLAN has no task that creates it (RT123 adds secret-scan, supply-chain,
  msrv, coverage, drift; RT118 creates fixtures-verify) — options: fold it into RT123's drift job as
  an RT123 sub-deliverable, or add RT123A with the next free RFR — evidence: CI-AND-RELEASE.md §4.8
  vs PROJECTPLAN §4 RE15.P1.` Fallback: implement it inside RT123 (no new id) and record the decision
  in the PR; if the owner prefers a separate task, it is a letter-suffixed `RT123A` with the next free
  `RFR-n`.
- `OPEN: release artifact ownership — CI-AND-RELEASE.md §6.3/§7 describes a macOS .pkg, while
  PROJECTPLAN RT124 names a tagged build with SHA256SUMS and minisign but not the .pkg builder —
  options: build the .pkg in RT124, or ship only the tarball/deb in RE15 and add the pkg in a
  letter-suffixed task — evidence: CI-AND-RELEASE.md §6.3, PROJECTPLAN §4 RT124.` Fallback: follow
  CI-AND-RELEASE.md §6 exactly; record the artifact list in RT125.

**Risks**

- `R-8` false green — mitigation: a skipped job fails the aggregator; the drift job runs the verifier;
  a doc cannot claim an unbuilt guard.
- `R-14` fixture drift — mitigation: `scripts/fixtures-verify.sh` is a gate step.
- `R-16` Kani/nightly churn — mitigation: scheduled lane only; not a required context.
- `R-5` a release claims byte parity — mitigation: `CI-AND-RELEASE.md` and the README cite the tier
  rules; no release note claims byte outside the proven rows.
