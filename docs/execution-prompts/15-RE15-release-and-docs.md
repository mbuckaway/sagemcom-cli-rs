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
    `CODINGSTANDARDS-COPYRIGHT.md`; the ID namespace in `docs/00-README.md` §"ID namespace (frozen)"
    and the doc-maintenance rules in `PROJECTPLAN.md` §5.8 (`doc-contracts.md`,
    `id-namespaces.md` and `epic-prompt-contract.md` are not committed; do not cite them as files).
12. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

## Mission

Deliver, in order:

1. **RT123** — full CI gate. Trace `RFR-73`. Add `secret-scan` (gitleaks), `supply-chain`
   (`cargo deny` + `cargo audit` + `cargo machete`), `msrv` (`cargo hack --rust-version`), `drift`
   (`scripts/fixtures-verify.sh`, `scripts/parity-tests-verify.sh --check` and the no-skip check), the
   live-reboot grep in `lint`, and extend the `if: always()` aggregator to every job. Create
   `scripts/validate-rust.sh`. Acceptance: a failing test fails the gate; a skipped heavy job fails
   the aggregator; the required contexts match `CI-AND-RELEASE.md`; coverage below 90/90 or a zero
   branch count fails.
2. **RT124** — signed release pipeline. Trace `RFR-73`. Build the tag-driven workflow: a Developer
   ID-signed, notarized macOS `.pkg` (both binaries, service templates, `LICENSE`, `README.txt`,
   `daemon.toml.example`) inside a signed, notarized `.dmg`; arm64/amd64 Ubuntu `.deb`;
   `SHA256SUMS` + `SHA256SUMS.minisig`. Apple identifiers are `vars.*`; certificates, the App Store
   Connect key and the minisign secret are `secrets.*`. No `.tar.gz`, no installer bootstrap.
   Acceptance: the guard selftest passes; a non-ancestor tag and a tag != workspace version fail; the
   payload list is staged in full; the round-trip jobs verify the published `.dmg`/`.pkg`/`.deb`.
   The tag-driven dry run needs the operator's signing material and a tag, so it is a named
   `BLOCKING:` and its Exit is not claimed.
3. **RT125** — `CI-AND-RELEASE.md` and runbooks. Trace `RFR-74`. Acceptance: every workflow job
   described; a not-yet-built guard marked planned; the failure table and release checklist complete.
4. **RT126** — README, sheets, prompts, ID-integrity row, cutover blocker truth. Trace `RFR-74`.
   Acceptance: every epic has a sheet and a prompt citing the frozen IDs; the README commands run; the
   ID-integrity row is green; every `unverified` parity row maps to a named open blocker or exclusion
   (`get_logs`, `run_speed_test`, `get_wan_status`/`WanStatus`, the legacy `login`/`logout` halves).

**Epic exit.** `RE15.P1`: a deliberately failing test fails the gate; a skipped job fails the
aggregator; required contexts match the doc. `RE15.P2`: a dry-run release passes every job; every doc
link resolves; the ID-integrity row is green; no doc states a not-yet-built guard as a fact. The P2
Exit is **not** met while the dry-run blocker is open; report `blocked (P2 dry run unexecuted)`.

**Entry condition.** `RE14.P2` Exit and `RE15.P1` Exit for P2. RE14.P2 Exit is met when the cutover
audit is green **or lists every named blocker** (`PROJECTPLAN.md` §3 RE14.P2; RE14 sheet §11); at
`82beb2e` it lists them, so proceed. The five open blockers (REST, PortMapping, live reboot,
RE13.P2, Kani) stay open; they are not this epic's to close.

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

Coverage is the merged unit+functional form, never unit-only. `cargo audit` takes no `--locked`. The
two drift scripts exist as of RE14; wire them, do not recreate them.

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
`CI-AND-RELEASE.md` §3. The release dry run needs the operator's vars/secrets and a tag; record it as
a named `BLOCKING:` with the exact commands and do not claim it performed. No release tag is pushed
by an agent.

## Definition of done

- All 4 tasks done with the provable acceptance demonstrated.
- The gate has every job in `CI-AND-RELEASE.md` §3, one required context `Gate success`, no
  trigger-level `paths:`.
- The release workflow builds the signed pkg-in-dmg and the two `.deb` files, with the full payload
  staged; its tag-driven dry run is a named `BLOCKING:` (operator material + tag), and the epic is
  reported `blocked (P2 dry run unexecuted)`.
- `CI-AND-RELEASE.md` describes every job; a planned guard is marked planned; every doc link resolves.
- The README commands run; every epic has a sheet and a prompt with the frozen IDs; the index
  `docs/00-README.md` is current.
- The `REVIEW-FINDINGS.md` ID-integrity row is green; the no-agent-reboot grep is recorded.
- Every `unverified` parity row maps to a named open blocker or exclusion; the five external blockers
  remain open and named.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- No **new** `BLOCKING:` beyond the recorded release-dry-run blocker; every `OPEN:` closed with
  evidence, or carried with owner and command. The external blockers (REST, PortMapping, live reboot,
  RE13.P2, Kani) stay named and open.

## Finish

Hand back: branch + PR link; pinned toolchain; the workflow inventory and job graph; the required
context; the release-dry-run blocker and the vars/secrets checklist; the doc-link check; the
ID-integrity row; `OPEN:` decisions; or the exact `BLOCKING:` line and the last green commit SHA.
