> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE0 · Walking skeleton and operator live-read baseline

You are the executing agent for epic **`RE0`** of `sagemcom-cli-rs`. You own the workspace skeleton,
the first vertical slice of `crates/sagemcom-api` (`transport.rs`, `auth.rs` SHA512, `client.rs`
login/get), the `sagemcom` CLI root with one `get` command, the loopback fake modem, the CI gate
skeleton, and the operator-gated live-read harness. Why it matters: nothing else in the plan starts
until one read crosses every layer it will ever cross, mocked at the network edge. This epic ships
**no reboot code path**.

This prompt is 1:1 with `docs/epic-task-sheets/00-RE0-walking-skeleton.md`: the same `RT01`–`RT19`
tasks, the same `RFR-n` traces, the same gate. If they diverge, the sheet and the plan win and you
fix this prompt in the same PR.

Non-negotiable mandates, restated in every epic:

- strict TDD, tests first (Red → Green → Refactor → validate); one writer per task;
- `tdd-rust-writer` writes Rust; PR fixes by `pr-fix-rust-writer`;
- 90% line and 90% branch coverage, non-zero test count, never excluded, lowered, or vacuous;
- the pinned oracle is the only source of behaviour;
- **no agent reboots the modem.**

## Read first (in order)

1. `AGENTS.md` — the repo rules, including the hard "never reboot" rule.
2. `docs/PROJECTPLAN.md` — §1.1–§1.4 (vocabulary, hard rule, scope, carried blockers),
   §2.1–§2.2 (epic register and dependencies), §3 `RE0`, §4 `RE0` (RT01–RT19), §4.0 (`RFR-0`,
   `RFR-1`, `RFR-3`, `RFR-7`, `RFR-12`, `RFR-14`, `RFR-28`, `RFR-31`, `RFR-32`, `RFR-35`,
   `RFR-36`, `RFR-38`, `RFR-51`, `RFR-69`, `RFR-72`, `RFR-73`, `RFR-74`), §5.1, §5.6, §7.
3. `docs/ARCHITECTURE.md` — §2 (C1, C6), §5 (one-way dependency), §7.1 (login flow), §9
   (ADR-001, ADR-002, ADR-009), §10.
4. `docs/DESIGN.md` — §1 (module layout), §2 (workspace/toolchain), §3 (runtime, transport trait),
   §4.1 (legacy request), §6 (authentication), §7 (session), §12.3 (exit codes), §12.6 (`cli.toml`),
   §15.1 (test layers), §15.6 (fake modem).
5. `CODE_STRUCTURE.md` — crate boundaries and build order.
6. `docs/PARITY.md` — §0.2 (evidence markers), §2.2 (three byte conditions), §2.3 (statuses),
   §3.1 (`login`, `get_value_by_xpath`), §3.2 (`SHA512`, `Legacy envelope`), §3.4 (`Device`,
   `DeviceInfo` mapping), §4.4 (`-o json`, `errors`, `exit codes`, `config`, `global flags`),
   §5.1–§5.7 (fixtures, capture, secret hygiene).
7. `docs/CI-AND-RELEASE.md` — §3 (workflow inventory), §4.1–§4.5 (gate jobs), §5 (the one required
   context), §11 (local gate).
8. `docs/runbooks/live-acceptance.md` — **read only**. You may prepare commands and review a
   transcript. You may not execute any reboot step, ever.
9. `docs/spikes/phase-0-de-risk.md` — the existing recorded probes; your RT01–RT07 files extend it.
10. Source-oracle files (pinned; read behaviour here, never from memory):
    - `vendor/python-sagemcom-api/sagemcom_api/client.py` (`:151-197` digests, `:254-310`
      transport/envelope, `:555-651` login/get, `:642-663`)
    - `vendor/python-sagemcom-api/sagemcom_api/const.py` (`API_ENDPOINT`, `DEFAULT_TIMEOUT`,
      `DEFAULT_USER_AGENT`)
    - `vendor/python-sagemcom-api/sagemcom_api/enums.py`
    - `vendor/python-sagemcom-api/sagemcom_api/exceptions.py`
    - `vendor/python-sagemcom-api/sagemcom_api/models.py`
    - `vendor/python-sagemcom-api/sagemcom_api/action_error_exception_handler.py`
    - `vendor/saltrouter-cli/src/saltrouter_cli/cli.py` (`:37` exit codes, `:59-97` root,
      `:129-133` dry-run, `:319-374` get/tree/describe, `:1619-1625` system reboot)
    - `vendor/saltrouter-cli/src/saltrouter_cli/client.py`
    - `vendor/saltrouter-cli/src/saltrouter_cli/output.py` (`:95-142`)
    - `vendor/saltrouter-cli/src/saltrouter_cli/config.py` (`:6,11-25`)
11. Source-oracle tests:
    - `vendor/python-sagemcom-api/tests/unit/test_client_basic.py`
    - `vendor/python-sagemcom-api/tests/unit/test_encryption_method.py`
    - `vendor/python-sagemcom-api/tests/unit/test_request_retries.py`
    - `vendor/python-sagemcom-api/tests/unit/test_action_error_handler.py`
    - `vendor/python-sagemcom-api/tests/conftest.py`
    - `vendor/saltrouter-cli/tests/test_cli.py`, `vendor/saltrouter-cli/tests/test_client.py`,
      `vendor/saltrouter-cli/tests/conftest.py`
12. Standards: `CODINGSTANDARDS-RUST.md` (RS-1…RS-24), `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`; `CODINGSTANDARDS-SHELL.md` for
    RT07/RT18; `CODINGSTANDARDS-PYTHON.md` for RT03.
13. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

Do not open a file that is not in this list and then claim its behaviour. If a fact is missing,
write `OPEN:` with options and evidence.

## Mission

Deliver, in this order (the plan's phase order; P0 gates P1, P1 gates P2):

**`RE0.P0` — de-risk spikes (RT01–RT07).** Each probe records what was run, the observed result,
the decision it unblocks, and any `BLOCKING:`; a failed probe is recorded as-is and is not deleted.

1. **RT01** — edition-2024 workspace and MSRV probe → `docs/spikes/01-toolchain.md`.
   Trace `RFR-0`. Acceptance: literal `rustc -V`, every command's exit code, the `cargo hack` MSRV;
   throwaway tree deleted.
2. **RT02** — `axum` over `UnixListener` probe → `docs/spikes/02-axum-uds.md`. Trace `RFR-69`.
   Acceptance: names the shape that compiled, exact versions, whether socket 0600 is set before the
   first accept.
3. **RT03** — pyhumps acronym probe → `docs/spikes/03-pyhumps.md`. Trace `RFR-28`.
   Acceptance: literal `humps.decamelize` output for `SNMP`, `CLID`, `gui_firmware_version`,
   `guiapi_version` and the 37 fixture keys; serde names fixed from that output.
4. **RT04** — float corpus → `docs/spikes/04-floats.md`. Trace `RFR-31`.
   Acceptance: every surface classified `byte`/`semantic`; no `byte` claim without a corpus row.
5. **RT05** — `gui_xpaths.json` provenance → `docs/spikes/05-xpaths-provenance.md`. Trace `RFR-51`.
   Acceptance: evidence plus recommendation; unresolved → the exact `BLOCKING:`.
6. **RT06** — reboot dry-run shape → `docs/spikes/06-reboot-dry-run.md`. Trace `RFR-7`.
   Acceptance: records `method: reboot`, `xpath: Device`, `parameters.source: GUI`, the dry-run
   wrapper, and proves nothing was sent. **Do not connect to a modem.**
7. **RT07** — fixture manifest and verifier → `fixtures/python-sagemcom-api/manifest.json`,
   `scripts/fixtures-verify.sh`, `docs/spikes/07-fixture-manifest.md`. Trace `RFR-72`.
   Acceptance: offline hash re-computation exits 0; a one-byte change fails; no credential in the
   probe.

**`RE0.P1` — walking skeleton (RT08–RT17 plus RT11A).**

8. **RT08** — virtual-root workspace and three manifests. Trace `RFR-0`. Acceptance: `cargo metadata`
   lists exactly three members; API crate has no CLI/daemon dependency.
9. **RT09** — quality configs (`rust-toolchain.toml`, `rustfmt.toml`, `clippy.toml`, `deny.toml`,
   `.config/nextest.toml`, `[workspace.lints]`). Trace `RFR-0`. Acceptance: the five tools exit 0 on
   the stubs; a lint-violating stub fails clippy.
10. **RT10** — CI gate skeleton with the `Gate success` aggregator. Trace `RFR-73`. Acceptance: a
    broken test fails the gate; a skipped heavy job fails the aggregator; no trigger-level `paths:`.
11. **RT11** — `Transport` trait and `ReqwestTransport`. Trace `RFR-14`. Acceptance: method/URL/form
    field asserted; non-UTF-8 body survives; no `async-trait`.
11A. **RT11A** — CLI TLS flags (`--ca-cert`, `--insecure`). Trace `RFR-38`. Acceptance: the flags
     reach `ReqwestTransport`; `--ca-cert` adds the anchor; an unreadable PEM exits 2.
12. **RT12** — SHA512 digests and envelope serializer. Traces `RFR-12`, `RFR-14`. Acceptance: golden
    decoded `req`; `hashlib` vector match; action ids assigned at send.
13. **RT13** — minimal `Client` (`login`, `logout`, `get_value_by_xpath`). Traces `RFR-1`, `RFR-3`.
    Acceptance: `login_success`, `xpath_value` and `api_logout_legacy` replay; 401 → `Authentication`;
    one `logIn` with `priority: true`.
14. **RT14** — fake modem on `127.0.0.1:0`. Trace `RFR-0`. Acceptance: usable from `tokio::test`,
    loopback only, records method/xpath/action count, all five failure modes reachable.
15. **RT15** — CLI root and minimal config. Traces `RFR-36`, `RFR-38`. Acceptance: help exits 0; the
    four-layer precedence test passes; no password in help.
16. **RT16** — minimal output and exit mapping. Traces `RFR-31`, `RFR-32`, `RFR-35`. Acceptance:
    separate stdout/stderr byte asserts; non-ASCII proof; exit 3/5/2 asserted.
17. **RT17** — `walking_skeleton_get_roundtrip`. Traces `RFR-3`, `RFR-31`. Acceptance: in the gate;
    loopback only; fails on envelope/digest drift; asserts one `logIn` and one `getValue`.

**`RE0.P2` — operator live-read baseline (RT18–RT19).**

18. **RT18** — `scripts/capture/live-read.sh`. Traces `RFR-1`, `RFR-3`. Acceptance: `--help` and
    `--dry-run` exit 0 and send nothing; the **operator** runs the live mode and commits the redacted
    transcript; no agent runs it.
19. **RT19** — walking-skeleton record and README build section. Trace `RFR-74`. Acceptance: a fresh
    checkout reaches a green `cargo nextest run` from the README; observed coverage numbers recorded.

**Epic exit.** `RE0.P0`: all seven probes recorded with `PASS`/`BLOCKING`. `RE0.P1`: fmt, clippy,
rustdoc, nextest and 90/90 coverage exit 0; three manifests resolve; the skeleton test is in the
gate; a 401 maps to exit 3. `RE0.P2`: the operator transcript is committed, redacted, and the
live-read `BLOCKING:` is cleared for M4.

**Entry condition.** `docs/` complete, `crates/` absent, both vendor trees at the pins and clean.
Before RT08, verify `docs/spikes/00-index.md` records `PASS` or `BLOCKING` for RT01–RT07. If it does
not, stop with `BLOCKING: Phase-0 spike record incomplete — record the missing probe or obtain the
decision.`

## Rules of engagement

- **Plan mode first.** Produce a plan containing: the task order above; for each task the failing
  test or probe command, the files touched, and the acceptance command; the serial-write order inside
  each crate; the `OPEN:`/`BLOCKING:` list. Do not write production code before the plan is
  acknowledged.
- **Topic branch:** `topic/re0-walking-skeleton`. Never commit to `main`. One PR for the epic,
  squash-merge, delete the branch.
- **Per-task agent tag.** Every task names its writer (`tdd-rust-writer`, `python-code-writer`,
  `shell-code-writer`, `config-writer`, `senior-software-developer`). One writer at a time within a
  compile unit (crate, module, project); parallel only across disjoint units. RT08–RT10 land before
  the crate code; RT11 → RT12 → RT13 is serial; RT15 → RT16 is serial; RT17 after RT13+RT14+RT15+RT16.
- **Do not invent APIs.** Mirror the source names and semantics: `logIn`, `getValue`, `session-id`,
  `auth-key`, `cnonce`, `request_id`, `priority`, `Python_Sagemcom`, the safe set `/=[]'@"` plus
  `_.-~`, compact JSON, `ensure_ascii=True` on the wire and stderr, `False` on stdout.
- **`OPEN:`** — a decision the source tree does not settle. Format: `OPEN: <question> — <options> —
  <evidence>`. Pick the option the source behaviour and repo constraints imply; record the choice and
  evidence in the PR body; update any changed contract in the same PR. An OPEN is never closed by
  silence.
- **`BLOCKING:`** — not resolvable from the repo. Format: `BLOCKING: <decision/dependency> — <exact
  decision needed>`. Stop the epic, leave the branch green at the last completed task, report it.
  Never guess, stub, or defer the decision. The carried blockers that bind this epic are the Phase-0
  probe results and the operator-availability item for RT18.
- **The reboot rule.** No instruction in this prompt authorises a live reboot. RT06 is a shape-only
  capture that sends nothing. If a task seems to need a live modem, it is operator-only and you stop
  with `BLOCKING:`.

## Development standards

- **Edition/MSRV/toolchain:** edition 2024, `resolver = "3"`, `rust-version = "1.88"`, host rustc
  1.100.1; coverage and Kani use `nightly-2026-11-05`.
- **Panics:** `#![forbid(unsafe_code)]` at every crate root; `[workspace.lints]` denies
  `unsafe_code`, `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `indexing_slicing`,
  `print_stdout`, `print_stderr`, `dbg_macro`. Tests may panic; library code may not.
- **Error types:** `thiserror` enum in `sagemcom-api`; `anyhow` only in the binaries. No stringly
  error at a public boundary; the oracle's string descriptions map to typed variants.
- **Banned crates:** `async-trait`, `chrono`, `ureq` (in this async app), `plist`, `sd-notify`,
  `tonic`/`prost`, any OpenSSL/system TLS. TLS is rustls.
- **Pin promotion:** library-first; add a dependency to `[workspace.dependencies]` with an exact pin
  on first use, never speculatively. `default-features = false` where the crate allows it.
- **Clocks/crypto:** digests use a Rust crypto crate, lowercase hex; the RNG seam is injectable so a
  test can reproduce nonces; no `rand` call inside a digest formula.
- **TDD placement/naming:** `-P unit` for pure logic, `-P integration` for the fake modem,
  `-P functional` for the end-to-end CLI; test names are snake_case and describe the behaviour
  (`walking_skeleton_get_roundtrip`, `api_login_sha512`). No `#[ignore]`, no feature-gated test.
- **Security:** password only from `SAGEMCOM_PASSWORD`/`SAGEMCOM_PW` or `.env`; never logged, never in
  argv-required position, never in a fixture. Redaction honours the oracle key-suffix rule.
- **Copyright:** the SPDX/copyright header required by `CODINGSTANDARDS-COPYRIGHT.md` on every new
  source file.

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
- **Branch / PR / merge gate** — `topic/re0-walking-skeleton`, one PR per epic, squash-merge, delete
  the branch; required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

## Validation gate

Run from the branch head. `RE0.P0` tasks record their probe's exit code; from `RE0.P1` the gate is:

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

Epic-specific assertions:

```sh
cargo nextest run -P functional -E 'test(=walking_skeleton_get_roundtrip)' --locked
cargo metadata --format-version 1 --no-deps | jq -e '[.packages[] | select(.name | startswith("sagemcom"))] | length == 3'
git -C vendor/python-sagemcom-api status --porcelain | wc -l    # expect 0
git -C vendor/saltrouter-cli status --porcelain | wc -l          # expect 0
git status --porcelain -- . ':(exclude)docs/spikes'              # RE0.P0 only; expect empty
```

All must exit 0, except the two `wc -l` checks, which must print `0`, and the RE0.P0 status check,
which must print nothing. A "green build with no test run" is not a pass: the non-zero count assert
and the coverage floor are part of the gate.

## Definition of done

- All 20 tasks done, each with its acceptance demonstrated in this PR.
- Every parity row this epic owns reads `match` only where its named gate test is in this PR and
  green: `login`, `get_value_by_xpath`, `Legacy envelope`, `SHA512`, `-o json`, `errors`,
  `exit codes`, `config`, `global flags`. Rows not yet proven stay `unverified` and are listed in the
  PR body.
- Coverage ≥90% line and ≥90% branch with a non-zero count; the observed numbers and test count are
  in the PR body; the only exclusion is `src/main\.rs$`.
- `cargo fmt`, clippy, rustdoc, nextest, coverage, deny, audit, machete, MSRV and
  `scripts/fixtures-verify.sh` are green; the required context `Gate success` is green.
- The three crate manifests resolve; the API crate has no CLI/daemon dependency.
- A crate-level README or module docs reflect what exists; no doc states a not-yet-built guard as a
  fact.
- No `BLOCKING:` and no `todo!()` in the delivered tree; every `OPEN:` is closed with a recorded
  decision and evidence.
- The live-read transcript is the operator's deliverable; agents produced only the harness and the
  dry-run proof.

## Finish

Hand back:

- the branch `topic/re0-walking-skeleton` and the PR link;
- the pinned toolchain used (edition 2024, MSRV 1.88, rustc 1.100.1, nightly `nightly-2026-11-05`);
- the stable seams future epics build on (`Transport`, `Envelope`, `Client`, `Config`, the fake modem
  API, the manifest schema);
- parity evidence: the row keys promoted and their test names, the observed coverage percentages and
  test count, the probe records with their statuses;
- every `OPEN:` decision with its evidence;
- or, if stopped: the exact `BLOCKING:` line and the last green commit SHA.
