> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE1 · Request pipeline, error taxonomy, session and retry

You are the executing agent for epic **`RE1`** of `sagemcom-cli-rs`. You own the request pipeline:
the error taxonomy and both error maps, the session state machine, request-id/cnonce policy, the
three retry policies, and the auth re-login layer. Why it matters: the envelope, the digests and the
error strings are the contract; every later epic (auth, models, CLI, daemon) is downstream of this
pipeline.

This prompt is 1:1 with `docs/epic-task-sheets/01-RE1-request-pipeline.md`: same `RT20`–`RT27`, same
`RFR-n` traces, same gate. If they diverge, the sheet and the plan win and you fix this prompt in the
same PR.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task with `pr-fix-rust-writer` for PR fixes;
90/90 line+branch coverage, non-zero count, never excluded; the pinned oracle is the only source of
behaviour; no agent reboots the modem.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §1.1–§1.4, §2.2, §3 `RE1`, §4 `RE1` (RT20–RT27), §4.0 (`RFR-14`–`RFR-18`,
   `RFR-22`–`RFR-27`), §5.1, §5.6.
3. `docs/ARCHITECTURE.md` — §5, §7.2 (one legacy action request), §9 (ADR-003, ADR-004), §2 (C1,
   C6).
4. `docs/DESIGN.md` — §4.1 (legacy request), §4.2 (response), §4.4 (request id and cnonce), §7
   (session and API mode), §8 (retry policy), §13 (errors).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §2.2–§2.3, §3.2 (all 14 rows), §3.3 (all 13 rows), §7.4 (OPEN items).
7. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §5, §11.
8. Source-oracle files:
   - `vendor/python-sagemcom-api/sagemcom_api/client.py` (`:97` session, `:151-157` nonce/request id,
     `:159-197` digests, `:232-283` retry + `__send` + invalid session, `:294-310` envelope,
     `:653-663` auth layer)
   - `vendor/python-sagemcom-api/sagemcom_api/exceptions.py` (`:30` inheritance)
   - `vendor/python-sagemcom-api/sagemcom_api/action_error_exception_handler.py` (`:41-94`)
   - `vendor/python-sagemcom-api/sagemcom_api/enums.py`
   - `vendor/saltrouter-cli/src/saltrouter_cli/client.py` (`:191-211` post, `:203` ids,
     `:245-283` request/results)
9. Source-oracle tests:
   - `vendor/python-sagemcom-api/tests/unit/test_action_error_handler.py`
   - `vendor/python-sagemcom-api/tests/unit/test_request_retries.py`
   - `vendor/python-sagemcom-api/tests/unit/test_client_basic.py` (session reset, error mapping)
   - `vendor/python-sagemcom-api/tests/unit/test_encryption_method.py` (lockout stop)
   - `vendor/python-sagemcom-api/tests/conftest.py`
10. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
11. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md` (§ decorator retry, exception-driven flow).

## Mission

Deliver, in order:

1. **RT20** — error taxonomy and request-level map. Traces `RFR-22`, `RFR-24`, `RFR-27`. Acceptance:
   table test per description; `is_unauthorized()` true for `Authentication`; poisoned lock →
   `Protocol`, not a panic.
2. **RT21** — action-level map and `ignore_unknown_paths` suppression. Traces `RFR-23`, `RFR-26`.
   Acceptance: the mixed fixture (`xpaths_mixed_errors.json`: one `XMO_NO_ERR` action, one
   `XMO_UNKNOWN_PATH_ERR` action, no `XMO_NON_WRITABLE_PARAMETER_ERR`) proves the path-error
   suppression; `NonWritableParameter` is proven with a synthetic reply; the map is gated on
   `XMO_REQUEST_ACTION_ERR` and skips `XMO_NO_ERR`; non-path errors are never suppressed.
3. **RT22** — status mapping and lossy decode. Trace `RFR-25`. Acceptance: status table for legacy
   400/404/other and REST 401/403/404/400; invalid UTF-8 keeps the replacement character.
4. **RT23** — session state machine. Traces `RFR-17`, `RFR-24`. Acceptance: login/logout/reset/REST
   transitions; `id=-1` and empty nonce after legacy logout; no public mutable field.
5. **RT24** — request-id/cnonce ranges plus the saltrouter compatibility mode. Traces `RFR-15`,
   `RFR-16`. Acceptance: 0, 499999, UINT_MAX and wrap boundaries; one flag switches all three
   behaviours; no range literal outside `auth.rs`.
6. **RT25** — three-way retry policy. Trace `RFR-18`. Acceptance: attempt counts per policy; no
   retry after send under `ConnectorOnly`; paused clock.
7. **RT26** — auth/session re-login layer. Traces `RFR-17`, `RFR-18`. Acceptance: one re-login + one
   retry, then failure; zero re-logins on success; never a second reboot-shaped send.
8. **RT27** — request-pipeline contract suite. Traces `RFR-14`–`RFR-18`. Acceptance: fails on a
   deliberate `auth-key`/`session-id` rename; exact compact JSON; not `#[ignore]`d.

**Epic exit.** `RE1.P1`: every §3.3 row has a named passing test; no `unwrap`/`expect`; the session
test proves `id=-1`, `nonce=""`, `request_id` reset. `RE1.P2`: the three policies and the auth layer
have named in-gate tests; the reboot-shaped test asserts exactly one send; the §3.2 retry row is
promotable.

**Entry condition.** `RE0.P1` Exit — the walking skeleton is green, `Transport` and `Envelope` exist
(RT11/RT12), and `docs/spikes/00-index.md` records `PASS`/`BLOCKING` for all seven probes. If the
spike record is incomplete, stop with `BLOCKING: Phase-0 spike record incomplete — record the
missing probe or obtain the decision.`

## Rules of engagement

- **Plan mode first.** Plan contents: task order RT20 → RT27; per task the failing test, files
  touched, acceptance command; the error-matrix table you will test; the `OPEN:` list. No production
  code before the plan is acknowledged.
- **Topic branch:** `topic/re1-request-pipeline`; PR-only `main`; one PR; squash-merge; delete the
  branch.
- **Per-task agent tag:** every task is `tdd-rust-writer`. One writer at a time inside
  `sagemcom-api`; RT27 assembles tests only after RT20–RT26 are green.
- **Do not invent APIs.** Mirror the source names and semantics: `XMO_*` description strings,
  `session-id`, `auth-key`, `cnonce`, `request_id`, `priority`, `persistent`, `ignore_unknown_paths`,
  `is_unauthorized()`. Keep the string descriptions verbatim; they are the wire contract.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; choose what the source and repo imply,
  record the choice and evidence in the PR, update any changed contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, leave the
  branch green at the last completed task, report. Never guess or stub.
- **Reboot rule:** RT25/RT26 prove a reboot-shaped request is never sent twice by using a mock. No
  live modem, no live reboot, never `sagemcom system reboot`, never `POST /v1/reboot`.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; coverage/Kani on
  `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`; tests may panic.
- One `thiserror` enum in `sagemcom-api`; `anyhow` only in binaries. No stringly-typed public error.
- Banned crates: `async-trait`, `chrono`, `ureq` (async app), `plist`, `sd-notify`, `tonic`/`prost`,
  OpenSSL/system TLS. Hand-code the retry loop; do not add a retry crate the plan does not name.
- Pin promotion: exact pins in `[workspace.dependencies]`, added on first use.
- Clocks/crypto: the clock and the RNG are injected traits; tests use paused time and fixed nonces;
  digests are lowercase hex.
- TDD placement/naming: unit for pure maps and transitions; integration for the loopback status
  mapping; names describe behaviour and carry the row key where the plan names one
  (`api_login_sha512`, `api_get_value_roundtrip`). No `#[ignore]`, no feature gate.
- Security: error messages never interpolate password/auth key/session id; `Debug` redacts.
- Copyright: the header required by `CODINGSTANDARDS-COPYRIGHT.md` on every new file.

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
- **Branch / PR / merge gate** — `topic/re1-request-pipeline`, one PR per epic, squash-merge, delete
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
cargo nextest run -P integration --locked --no-fail-fast
cargo +nightly-2026-11-05 llvm-cov nextest -P unit --locked --branch \
  --ignore-filename-regex 'src/main\.rs$' --fail-under-lines 90
cargo +nightly-2026-11-05 llvm-cov report --branch --json \
  --output-path target/llvm-cov.json
jq -e '.data[0].totals.lines.percent >= 90 and .data[0].totals.branches.percent >= 90' \
  target/llvm-cov.json
cargo deny --locked --config deny.toml check
cargo audit
cargo machete
cargo hack check --rust-version --workspace --all-targets --locked
./scripts/fixtures-verify.sh
```

Epic-specific:

```sh
! rg -n '\.(unwrap|expect)\(' crates/sagemcom-api/src --glob '!**/tests.rs'
cargo nextest run -P integration --locked --no-fail-fast
```

All must exit 0. Additionally, perform the mutation check and record it in the PR body: rename
`auth-key` to `auth_key` in the envelope serializer, confirm the contract suite fails, revert.

## Definition of done

- All 8 tasks done with acceptance demonstrated.
- Every §3.3 row this epic owns is `match` only where its named test is in this PR and green; the
  §3.2 rows `Legacy envelope`, `request id`, `cnonce`, `session state`, `Full`, `ConnectorOnly`,
  `None`, `Legacy logIn priority`, `Legacy logIn persistent` are promotable with their tests here.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body; only `src/main\.rs$`
  excluded.
- `Gate success` green (the single required context).
- No `BLOCKING:`, no `todo!()`; every `OPEN:` closed with a recorded decision.
- Crate docs reflect the error taxonomy and the retry policy; no doc claims a test that does not run.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (`ApiError`, `Session`, the
`RetryPolicy` enum, the injected clock); parity evidence (row keys + test names + coverage + test
count); `OPEN:` decisions with evidence; or the exact `BLOCKING:` line and the last green commit SHA.
