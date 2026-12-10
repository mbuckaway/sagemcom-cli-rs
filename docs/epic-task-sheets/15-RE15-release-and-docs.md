# Epic task sheet — RE15 · Full CI gate, release pipeline and documentation set

| Field | Value |
|---|---|
| Epic | `RE15` |
| Phase(s) | `RE15.P1`, `RE15.P2` |
| Milestone | `M10` |
| Size | M (4 tasks) |
| Owner role(s) | `config-writer`; `senior-software-developer` |
| Status | `blocked (P2 dry run unexecuted)` |
| Topic branch | `topic/re15-release-and-docs` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE15, §4 RE15, §4.0 (`RFR-73`, `RFR-74`); `CI-AND-RELEASE.md` §3–§11; `docs/00-README.md` §ID namespace |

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

- `RE14.P2` Exit and `RE15.P1` Exit for P2. RE14.P2 Exit is met when the cutover audit is green **or
  lists every named blocker** (`PROJECTPLAN.md` §3 RE14.P2; RE14 sheet §11); at `82beb2e` it lists
  them. The five open blockers stay open and are not this epic's to close.
- The gate's required context is exactly `Gate success` (`CI-AND-RELEASE.md` §5); no second context is
  added.
- Scope guards: no trigger-level `paths:` filter; the aggregator fails on `skipped`/`cancelled`; no doc
  states a not-yet-built guard as a fact.

## 3 Task breakdown

### RT123 — Full CI gate [INFRA]

- **Build:** Add the remaining jobs (`gitleaks`, `cargo deny`, `cargo audit`, `cargo machete`, MSRV,
  `drift` wiring `scripts/fixtures-verify.sh` and `scripts/parity-tests-verify.sh --check` and the
  no-skip check, the live-reboot grep in `lint`) and an `if: always()` aggregator that fails when a
  heavy job was skipped; ban trigger-level `paths:`. Create `scripts/validate-rust.sh` from the same
  job list.
- **Dev-steps:**
  - Red: push a branch with a failing test; observe the gate fail.
  - Green: add the jobs and the aggregator.
  - Refactor: one whitelist check for every needed job.
  - Validate: a skipped heavy job fails the aggregator.
- **Acceptance:** a failing test fails the gate; a skipped heavy job fails the aggregator; the required
  contexts match `CI-AND-RELEASE.md`; coverage below 90/90 or a zero branch count fails
  (`CI-AND-RELEASE.md` §3–§5); both parity scripts run in `drift` and fail on a drifted fixture or a
  missing named test.
- **RFR-trace:** `RFR-73` — `CI-AND-RELEASE.md` §3–§5.
- **Agent:** `config-writer`.

### RT124 — Signed release pipeline [INFRA]

- **Build:** The tag-driven workflow with tag == workspace version, tag ancestor of `main`, a pinned
  glibc build with a `GLIBC <=` assert, and this artifact set: a Developer ID-signed, notarized macOS
  `.pkg` carrying both binaries, both service templates, `LICENSE`, `README.txt` and
  `daemon.toml.example`; the same `.pkg` inside a signed, notarized `.dmg`; arm64/amd64 Ubuntu
  `.deb`; `SHA256SUMS` + minisign; a round-trip re-download/verify job. Apple identifiers come from
  `vars.*`; certificates, the App Store Connect key and the minisign secret come from `secrets.*`
  (plaintext vars cannot hold key material). No `.tar.gz` and no installer bootstrap.
- **Dev-steps:**
  - Red: `scripts/release-guard.sh --selftest` fails before the tag/version/ancestry guards exist.
  - Green: add the guard script and the workflow jobs.
  - Refactor: one version source for every job.
  - Validate: a tag that is not an ancestor of `main` fails; a tag != workspace version fails.
- **Acceptance:** the guard selftest passes; a tag that is not an ancestor of `main` and a tag that
  does not equal the workspace version both fail; the payload list is staged in full; the round-trip
  jobs verify the published `.dmg`/`.pkg`/`.deb` (`CI-AND-RELEASE.md` §6–§7). The tag-driven dry run
  needs the operator's signing material and a tag, so it is a named `BLOCKING:` and its Exit is not
  claimed.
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
  stated as present; the failure table and release checklist are complete (`CI-AND-RELEASE.md`
  §3–§11).
- **RFR-trace:** `RFR-74` — `docs/README.md`; `CI-AND-RELEASE.md` §3–§11.
- **Agent:** `senior-software-developer`.

### RT126 — README, epic sheets and execution prompts [DOC]

- **Build:** Update the README (install, usage, platform support, daemon caveat), produce one
  12-section sheet and one execution prompt per epic using the frozen IDs, record the ID-integrity
  check in `REVIEW-FINDINGS.md`, and correct the cutover blocker inventory: a named `BLOCKING:` or
  exclusion for `get_logs`, `run_speed_test`, `get_wan_status`/`WanStatus` and the legacy
  `login`/`logout` halves, the `logout` profile citation, and `PARITY.md` §8.1's "all 12 API rows"
  sentence. Also replace `cargo audit` in sheets 04/05/06/07/10 and prompts
  00/04/05/06/07/10/11, and replace the "no .dmg at v0.x" wording with the signed `.pkg`-in-`.dmg`
  set. Exclusions go in §7.2 prose, blockers in §7.3 prose, never a new row status (the checker
  accepts only `match|fixed|unverified|mismatch`).
- **Dev-steps:**
  - Red: run the ID-integrity check; list missing/gap ids.
  - Green: write the README, sheets and prompts; correct the blocker inventory.
  - Refactor: one index (`docs/00-README.md`) with the sheet/prompt table.
  - Validate: every command in the README runs.
- **Acceptance:** every epic has a sheet and a prompt that cite this plan's IDs without renumbering;
  the README commands run; the ID-integrity row is green (`docs/00-README.md` §ID namespace;
  `PROJECTPLAN.md` §5.8); every `unverified` row maps to a named open blocker or exclusion.
- **RFR-trace:** `RFR-74` — repository documentation.
- **Agent:** `senior-software-developer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-73` | RT123, RT124 | `CI-AND-RELEASE.md` contract |
| `RFR-74` | RT125, RT126 | `docs/README.md`; `CI-AND-RELEASE.md` §3–§11 |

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

- `gate.yml` gains `secret-scan`, `supply-chain`, `msrv` and `drift` alongside the existing `lint`,
  `docs`, `unit`, `coverage` and `gate-success`; the aggregator's whitelist grows to every job.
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
cargo audit
cargo machete
cargo hack check --rust-version --workspace --all-targets --locked
./scripts/fixtures-verify.sh
./scripts/parity-tests-verify.sh --check
```

The coverage block is the merged unit+functional form the `coverage` job already runs; coverage is
never unit-only. `cargo audit` takes no `--locked` (0.23 rejects it). The drift scripts exist as of
RE14; RT123 wires them into CI rather than creating them.

Epic-specific:

```sh
! rg -n '^\s*paths:|paths-ignore:' .github/workflows/gate.yml
rg -n '^  [a-z0-9-]+:$' .github/workflows/gate.yml
! rg -n '#\[ignore\]|autotests *= *false|required-features *=' crates/
bash scripts/validate-rust.sh
test -f docs/00-README.md
test -f docs/epic-task-sheets/00-RE0-walking-skeleton.md
test -f docs/execution-prompts/00-RE0-walking-skeleton.md
```

All must exit 0; the `paths:` and no-skip checks must find no match; the job list is reviewed against
`CI-AND-RELEASE.md` §3. The release dry run needs the operator's vars/secrets and a tag; it is
recorded as a named `BLOCKING:` in §12 and is not claimed as performed. No release tag is pushed by
an agent.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `config-writer` | RT123, RT124 |
| `senior-software-developer` | RT125, RT126 |

Sequential-writer rule: RT123 → RT124 (the gate before the release); RT125 after RT124 (document what
exists); RT126 after RT125 and after every epic's sheet/prompt exists. No two writers edit the same
workflow file.

## 9 PR & merge

- Branch `topic/re15-release-and-docs`; one PR (opened as a draft in RT123 for the gate's negative
  proofs); squash-merge; delete.
- PR body: each `RTnn` acceptance with the provable parts demonstrated; the job inventory; the
  required context `Gate success`; the release-dry-run blocker and the vars/secrets checklist; the
  doc link check; the ID-integrity row; every `OPEN:`; and the explicit
  `blocked (P2 dry run unexecuted)` status.
- Green-check: `Gate success` only.
- No tag is pushed from the PR; the dry run is the operator's, on a pre-release tag or a post-merge
  `workflow_dispatch`.

## 10 Deployment steps

RT124's release workflow deploys the tag-driven artifact set: a Developer ID-signed, notarized macOS
`.pkg` (binaries, service templates, `LICENSE`, `README.txt`, `daemon.toml.example`) inside a signed,
notarized `.dmg`; arm64/amd64 Ubuntu `.deb`; `SHA256SUMS` and `SHA256SUMS.minisig`. No `.tar.gz` and
no installer bootstrap. The dry run is on a pre-release tag. The operator's live acceptance is
separate (`runbooks/live-acceptance.md`) and is not run by this epic; no agent reboots the modem.

## 11 Exit criteria

`RE15.P1` Exit:

- [ ] A deliberately failing test fails the gate.
- [ ] A skipped heavy job fails the aggregator.
- [ ] The required contexts match `CI-AND-RELEASE.md`.

`RE15.P2` Exit (not met while the dry-run blocker is open):

- [ ] A dry-run release on a pre-release tag passes every job. **`BLOCKING:` — operator material.**
- [ ] Every doc link resolves.
- [ ] The `REVIEW-FINDINGS.md` ID-integrity row is green.
- [ ] No doc states a not-yet-built guard as a fact.
- [ ] Every `unverified` parity row maps to a named open blocker or exclusion.

Status line: `2026-12-10 — RE15 delivered on topic/re15-release-and-docs (PR #32) and blocked on P2: gate.yml runs eight jobs plus the aggregator (green on HEAD, run 48620435264; the negative proofs are run 48618727885 (failing test) and 48619887728 (skipped unit)); kani.yml is the weekly lane; release.yml builds the signed pkg-in-dmg and both debs; the guard, install and parity scripts selftest; the release dry run has not run — operator signing material and a tag are required. No reboot was run.`

## 12 Open questions & risks

**Open questions**

- `RESOLVED (RE14, 82beb2e): parity-tests-verify.sh owner — scripts/parity-tests-verify.sh now exists;
  RT123 only wires it into the drift job. No new task, no RT123A.`
- `DECIDED: release artifact set — signed/notarized macOS .pkg (full payload) inside a
  signed/notarized .dmg; arm64/amd64 Ubuntu .deb; SHA256SUMS + minisign. No tarball, no installer
  bootstrap.`
- `BLOCKING: release dry run — the operator must populate the vars
  (DEVELOPER_ID_APPLICATION_IDENTITY, DEVELOPER_ID_INSTALLER_IDENTITY, APPSTORE_API_KEY_ID,
  APPSTORE_API_ISSUER_ID, BUILD_IMAGE_UBUNTU, CARGO_DEB_VERSION) and secrets
  (APPLE_SIGNING_CERTIFICATES_P12, APPLE_SIGNING_CERTIFICATES_PASSWORD, APPSTORE_API_PRIVATE_KEY,
  MINISIGN_SECRET_KEY), generate and commit packaging/minisign.pub, then run the dry run. No agent
  may push the tag.` RE15 reports `blocked (P2 dry run unexecuted)`. Owner: operator.

**Risks**

- `R-8` false green — mitigation: a skipped job fails the aggregator; the drift job runs the verifier;
  a doc cannot claim an unbuilt guard.
- `R-14` fixture drift — mitigation: `scripts/fixtures-verify.sh` is a gate step.
- `R-16` Kani/nightly churn — mitigation: scheduled lane only; not a required context.
- `R-5` a release claims byte parity — mitigation: `CI-AND-RELEASE.md` and the README cite the tier
  rules; no release note claims byte outside the proven rows.
