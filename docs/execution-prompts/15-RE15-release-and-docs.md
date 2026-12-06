> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE15 · Full CI gate, release pipeline and documentation set

You are the executing agent for epic **`RE15`** of `sagemcom-cli-rs`. You own the full merge gate, the
tag-driven release pipeline, `CI-AND-RELEASE.md` and the runbooks, the README, the 16 epic sheets and
16 execution prompts, and the ID-integrity row in `REVIEW-FINDINGS.md`. Why it matters: this is the
epic that makes the port shippable and makes every claim in the repository checkable.

This prompt is 1:1 with `docs/epic-task-sheets/15-RE15-release-and-docs.md`: same `RT123`–`RT126`, same
`RFR-n` traces, same gate.

Mandates: test-first CI changes; `config-writer` for the workflows, `senior-software-developer` for the
docs; 90/90 line+branch non-zero never excluded; no agent pushes a release tag; no agent reboots the
modem.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §2.1–§2.2, §3 `RE15`, §4 `RE15` (RT123–RT126), §4.0 (`RFR-73`, `RFR-74`),
   §5.2 (CI gates), §5.8, §7 (M10 and plan-done).
3. `docs/ARCHITECTURE.md` — §8 (deployment), §10.
4. `docs/DESIGN.md` — §15.3 (coverage and CI gates), §16.
5. `CODE_STRUCTURE.md`.
6. `docs/CI-AND-RELEASE.md` — §1–§11 (the whole contract; §5 required contexts, §6 release, §8 live
   reboot, §11 local gate).
7. `docs/PARITY.md` — §8 (cutover checklist and totals).
8. `docs/runbooks/release.md`, `docs/runbooks/daemon-install.md`,
   `docs/runbooks/live-acceptance.md`.
9. Source-oracle files: none for the workflows; the docs cite the pins in `docs/PINS.md`.
10. Source-oracle tests: none.
11. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SHELL.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
    `CODINGSTANDARDS-COPYRIGHT.md`; the epic-prompt contract and id-namespaces references named in
    `PROJECTPLAN.md` §5.8 / `AGENTS.md`.
12. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

## Mission

Deliver, in order:

1. **RT123** — full CI gate. Trace `RFR-73`. Acceptance: a failing test fails the gate; a skipped
   heavy job fails the aggregator; the required contexts match `CI-AND-RELEASE.md`; coverage below
   90/90 fails.
2. **RT124** — release pipeline. Trace `RFR-73`. Acceptance: a pre-release-tag dry run passes; a
   non-ancestor tag fails; the round-trip job verifies the artifact.
3. **RT125** — `CI-AND-RELEASE.md` and runbooks. Trace `RFR-74`. Acceptance: every workflow job
   described; a not-yet-built guard marked planned; the failure table and release checklist complete.
4. **RT126** — README, sheets, prompts, ID-integrity row. Trace `RFR-74`. Acceptance: every epic has a
   sheet and a prompt citing the frozen IDs; the README commands run; the ID-integrity row is green.

**Epic exit.** `RE15.P1`: a deliberately failing test fails the gate; a skipped job fails the
aggregator; required contexts match the doc. `RE15.P2`: a dry-run release passes every job; every doc
link resolves; the ID-integrity row is green; no doc states a not-yet-built guard as a fact.

**Entry condition.** `RE14.P2` Exit and `RE15.P1` Exit for P2. If `RE14` is not green, stop with
`BLOCKING: RE14.P2 not green — the parity gate is not ready for a release gate.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT123 → RT126 order; per task the failing check, files,
  acceptance command; the job inventory with `needs:`; the release job graph; the doc-link list; the
  ID-integrity method; the `OPEN:` list.
- **Topic branch:** `topic/re15-release-and-docs`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** RT123/RT124 `config-writer`; RT125/RT126 `senior-software-developer`. No two
  writers edit the same workflow file.
- **Do not invent APIs or jobs.** The workflow inventory is `CI-AND-RELEASE.md` §3: `gate.yml` with
  `secret-scan`, `lint`, `docs`, `unit`, `coverage`, `supply-chain`, `msrv`, `drift`, `gate-success`;
  `kani.yml` weekly; `release.yml` with `prepare`, `build-macos`, `build-linux`, `integrity`,
  `publish`, `roundtrip-macos`, `roundtrip-deb`, `promote`.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report.
- **Reboot rule:** the release guard checks `LIVE_ACCEPTANCE_SHA`; it does not run the live reboot.
  `runbooks/live-acceptance.md` remains operator-only. Do not push a tag from an agent.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Workflows: runner labels from `CI-AND-RELEASE.md` §2.2; exact action pins; no trigger-level
  `paths:`/`paths-ignore:`; `gate-success` uses `if: always()` and fails on `skipped`/`cancelled`.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
- Coverage floor: the `jq` assert on both line and branch; never edit the floor in a release PR.
- Supply chain: `cargo deny` with a reasoned `skip`; `cargo audit`; `cargo machete` without
  `--with-metadata`; `cargo hack --rust-version` without `--ignore-private`.
- Docs: every command is copied from a workflow or the local gate; a planned guard is marked planned;
  no link is broken.
- Copyright: the standard header on scripts and docs that carry one.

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
- **Branch / PR / merge gate** — `topic/re15-release-and-docs`, one PR per epic, squash-merge,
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

Run `./scripts/parity-tests-verify.sh` from the first commit that creates it; until then, omit that
line and record why in the PR body.

Epic-specific:

```sh
! rg -n '^\s*paths:|paths-ignore:' .github/workflows/gate.yml
rg -n '^  [a-z0-9-]+:$' .github/workflows/gate.yml
test -f docs/00-README.md
test -f docs/epic-task-sheets/00-RE0-walking-skeleton.md
test -f docs/execution-prompts/00-RE0-walking-skeleton.md
```

All must exit 0; the `paths:` check must find no match; the job list is reviewed against
`CI-AND-RELEASE.md` §3. The release dry run is performed on a pre-release tag and recorded; no release
tag is pushed by an agent.

## Definition of done

- All 4 tasks done with acceptance demonstrated.
- The gate has every job in `CI-AND-RELEASE.md` §3, one required context `Gate success`, no
  trigger-level `paths:`.
- The release workflow's dry run on a pre-release tag passes, including the round-trip job.
- `CI-AND-RELEASE.md` describes every job; a planned guard is marked planned; every doc link resolves.
- The README commands run; every epic has a sheet and a prompt with the frozen IDs; the index
  `docs/00-README.md` is current.
- The `REVIEW-FINDINGS.md` ID-integrity row is green; the no-agent-reboot grep is recorded.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- No `BLOCKING:`/`todo!()`; every `OPEN:` closed with evidence.

## Finish

Hand back: branch + PR link; pinned toolchain; the workflow inventory and job graph; the required
context; the release dry-run evidence (tag, result, round-trip); the doc-link check; the ID-integrity
row; `OPEN:` decisions; or the exact `BLOCKING:` line and the last green commit SHA.
