> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE5 · Action primitive and public Rust API

You are the executing agent for epic **`RE5`** of `sagemcom-cli-rs`. You own `action.rs`'s primitive
(builders, batch, positional outcomes, unwrap, capability, `parse_json`, `get_many`, `rpc`), the
crate's public surface (`lib.rs`, rustdoc, doctest, `Debug` redaction) and the contract suite. Why it
matters: this is the shared substrate for the CLI's raw commands and for every typed method; a wrong
action object or a reordered field is a wire defect.

This prompt is 1:1 with `docs/epic-task-sheets/05-RE5-action-primitive-public-api.md`: same
`RT53`–`RT59`, same `RFR-n` traces, same gate.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes; 90/90
line+branch non-zero never excluded; the pinned oracle is the only source of behaviour; no agent
reboots the modem.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §2.2, §3 `RE5`, §4 `RE5` (RT53–RT59), §4.0 (`RFR-0`, `RFR-60`–`RFR-65`),
   §5.1.
3. `docs/ARCHITECTURE.md` — §6.1 (action primitive), §9 (ADR-001, ADR-004).
4. `docs/DESIGN.md` — §9 (action primitive), §14 (logging and redaction), §5.3 (ordering), §5.6
   (tiers).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §4.5 (all 12 rows), §2.2–§2.3.
7. `docs/CI-AND-RELEASE.md` — §3, §4.3–§4.5, §5, §11.
8. Source-oracle files:
   - `vendor/saltrouter-cli/src/saltrouter_cli/client.py` (`:88-96` actions, `:191-211` post,
     `:203` ids, `:245-283` request/results, `:285-294` unwrap, `:328-331` rpc)
   - `vendor/python-sagemcom-api/sagemcom_api/client.py` (`:220-230`, `:642-726` for the value
     shapes the primitive must carry)
9. Source-oracle tests:
   - `vendor/saltrouter-cli/tests/test_client.py`
   - `vendor/saltrouter-cli/tests/test_cli.py`
   - `vendor/saltrouter-cli/tests/conftest.py`
   - `vendor/python-sagemcom-api/tests/unit/test_client_basic.py` (value shapes)
10. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
11. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md` (dict order, `**extra`, `zip(strict=True)`).

## Mission

Deliver, in order:

1. **RT53** — action builders. Trace `RFR-60`. Acceptance: a golden per builder; `logOut` has no
   xpath; optional `uid`; insertion order.
2. **RT54** — batch and positional outcomes. Trace `RFR-61`. Acceptance: three-action mixed test;
   request-level abort; positions 0/1/2.
3. **RT55** — unwrap, multi-node, capability. Trace `RFR-62`. Acceptance: scalar/list/multi-key
   rules; capability visible.
4. **RT56** — `parse_json` and `get_many`. Traces `RFR-63`, `RFR-65`. Acceptance: trailing-comma
   vector; 91 keys → 90/1; failed key recorded.
5. **RT57** — `rpc` and the CLI-layer reboot override. Trace `RFR-64`. Acceptance: generic keeps
   caller parameters; the CLI path overrides in RE8; dry-run sends nothing.
6. **RT58** — public surface, rustdoc, doctest, `Debug` redaction. Trace `RFR-0`. Acceptance:
   `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`; doctest green;
   `<redacted>` for password/auth key/session; every `pub` documented.
7. **RT59** — raw-action contract suite. Traces `RFR-60`–`RFR-65`. Acceptance: every §4.5 row named;
   a reordered object fails; no live modem.

**Epic exit.** `RE5.P1`: every §4.5 row has a named test; a dry-run serializes and sends nothing; no
typed method regresses. `RE5.P2`: docs build; the README example is a doctest; `lib.rs` exports only
the documented API; `Debug` redacts; no CLI/daemon dependency.

**Entry condition.** `RE1.P1` and `RE3.P1` Exit. If `docs/spikes/00-index.md` is incomplete, stop with
`BLOCKING: Phase-0 spike record incomplete — record the missing probe or obtain the decision.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT53 → RT59 order; per task the failing test, files, acceptance
  command; the builder golden table; the public API list; the `OPEN:` list.
- **Topic branch:** `topic/re5-action-primitive-public-api`; PR-only `main`; one PR; squash-merge;
  delete.
- **Per-task agent tag:** all `tdd-rust-writer`; serial inside `sagemcom-api`; RT58 after RT53–RT57;
  RT59 last.
- **Do not invent APIs.** Mirror the source method names and wire keys: `getValue`, `setValue`,
  `addChild`, `deleteChild`, `logIn`, `logOut`, `rpc`, `capability`, `uid`, `parameters`. The generic
  `rpc` never rewrites caller parameters; only the CLI layer forces `{"source":"GUI"}` for `reboot`.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report.
- **Reboot rule:** RT57 proves the shape with a dry-run; no live send. The real reboot path is RE4's
  mocked implementation, not this epic.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed `thiserror` errors; the outcome type carries `ok`/`value`/`parameters`/`error`.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
  `serde_json/preserve_order` is required; no key sorting.
- Pin promotion: exact pins on first use; no speculative crate.
- Clocks/crypto: no new clock use; the doctest uses the fake modem, no network.
- TDD placement/naming: unit for builders, unwrap, parse, chunking, RPC; the doctest is a test; names
  describe the §4.5 row they prove and must not be `#[ignore]`d.
- Security: `Debug` redaction is a test, not a comment.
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
- **Branch / PR / merge gate** — `topic/re5-action-primitive-public-api`, one PR per epic,
  squash-merge, delete the branch; required context `Gate success`.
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
cargo test --doc --workspace --locked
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
! rg -n 'unwrap\(|expect\(' crates/sagemcom-api/src
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --doc --workspace --locked
```

All must exit 0. The PR body lists every `pub` item and confirms a rustdoc paragraph for each.

## Definition of done

- All 7 tasks done with acceptance demonstrated.
- Every §4.5 row is green with its named test in this PR: the eleven primitive rows as `match`/`fixed`
  (`request(actions)` under `RD-8`), and the `rpc` row `unverified` until RE8's `cmd_rpc`; a reordered
  action object fails the suite.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- The doctest runs in the gate; the crate README example compiles; `Debug` redaction asserted.
- The API crate has no CLI/daemon dependency.
- No `BLOCKING:`/`todo!()`; every `OPEN:` closed with evidence.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (the `Action` builders, the outcome
type, the unwrap helper, the public API list); parity evidence (row keys + test names + coverage +
count); `OPEN:` decisions; or the exact `BLOCKING:` line and the last green commit SHA.
