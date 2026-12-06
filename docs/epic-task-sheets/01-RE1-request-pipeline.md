# Epic task sheet — RE1 · Request pipeline, error taxonomy, session and retry

| Field | Value |
|---|---|
| Epic | `RE1` |
| Phase(s) | `RE1.P1`, `RE1.P2` |
| Milestone | `M2` |
| Size | M (8 tasks) |
| Owner role(s) | `tdd-rust-writer` |
| Status | `pending` |
| Topic branch | `topic/re1-request-pipeline` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE1, §4 RE1, §4.0 (`RFR-14`–`RFR-18`, `RFR-22`–`RFR-27`); `PARITY.md` §3.2, §3.3; `DESIGN.md` §4.1, §4.4, §7, §8, §13 |

## 1 Objective & outcome

A caller's request is authenticated, serialized, sent, decoded and error-mapped exactly as the
pinned oracle does. After this epic, every request- and action-level error has its exact variant,
session state resets correctly, and the three retry policies plus the auth re-login layer are
proven.

Exact ownership: `crates/sagemcom-api/src/errors.rs`, `session.rs`, `retry.rs`, the envelope portion
of `action.rs`, and the transport-facing request path in `transport.rs`. RE0 created these files with
minimal slices; this epic completes the pipeline.

Non-goals: no new digest method (RE2), no models (RE3), no reboot/speed test (RE4), no CLI changes
(RE6), no REST endpoint beyond what the error map must name (RE2).

## 2 Prerequisites & entry criteria

- `RE0.P1` Exit: the walking skeleton is green; `Transport` and `Envelope` exist (RT11/RT12).
- `docs/spikes/00-index.md` records `PASS` or `BLOCKING` for all seven probes; RT04's float decision
  is available because the envelope's compact JSON is a `byte` surface.
- The pinned oracle tests named in each task are readable in `vendor/`.
- Scope guards: this epic must not change the wire shape proven in RE0, must not add a retry to a
  non-idempotent path, and must not introduce `unwrap`/`expect` in `src/`.

## 3 Task breakdown

### RT20 — Error taxonomy and request-level map [PORT]

- **Build:** Define `ApiError` with the oracle's variants and `is_unauthorized()`; map
  `XMO_AUTHENTICATION_ERR`, `XMO_ACCESS_RESTRICTION_ERR`, `XMO_MAX_SESSION_COUNT_ERR`,
  `XMO_LOGIN_RETRY_ERR` and the fallback; handle `XMO_INVALID_SESSION_ERR` by resetting
  id/nonce/request-id before raising.
- **Dev-steps:**
  - Red: write the description → variant table test and the invalid-session reset test.
  - Green: implement the enum and both maps.
  - Refactor: one private `map_description`; no string comparison outside it.
  - Validate: a poisoned lock becomes `Protocol`, not a panic.
- **Acceptance:** each description maps to its exact variant in a table test;
  `Authentication.is_unauthorized()` is true; a poisoned lock becomes `Protocol`, not a panic
  (`action_error_exception_handler.py:48-52`; `client.py:279-283`; `exceptions.py:30`).
- **RFR-trace:** `RFR-22`, `RFR-24`, `RFR-27` — rows `XMO_AUTHENTICATION_ERR` … `any other
  description`, `XMO_INVALID_SESSION_ERR`, `AuthenticationException <: UnauthorizedException`
  (§3.3).
- **Agent:** `tdd-rust-writer`.

### RT21 — Action-level error map and suppression [PORT]

- **Build:** Map `XMO_NON_WRITABLE_PARAMETER_ERR`, `XMO_INVALID_PATH_ERR` and
  `XMO_UNKNOWN_PATH_ERR` only when the request description is `XMO_REQUEST_ACTION_ERR`; apply
  `ignore_unknown_paths` to the two path errors only.
- **Dev-steps:**
  - Red: write the mixed-error fixture test (`xpaths_mixed_errors.json`).
  - Green: implement the action-level map with the suppression predicate.
  - Refactor: express suppression as one predicate, not nested `if`s.
  - Validate: a non-path action error is never suppressed.
- **Acceptance:** `xpaths_mixed_errors.json` holds one `XMO_NO_ERR` success action and one
  `XMO_UNKNOWN_PATH_ERR` action, and no `XMO_NON_WRITABLE_PARAMETER_ERR`; replayed through the
  action-level map it proves the path error is suppressed, while the `NonWritableParameter` variant
  is proven with a synthetic reply (as `vendor/python-sagemcom-api/tests/unit/test_client_basic.py:1238`
  does); a non-path action error is never suppressed. The action-level map runs only when the request
  description is `XMO_REQUEST_ACTION_ERR` and skips `XMO_NO_ERR`
  (`action_error_exception_handler.py:50-66`).
- **RFR-trace:** `RFR-23`, `RFR-26` — rows `XMO_NON_WRITABLE_PARAMETER_ERR`, `XMO_INVALID_PATH_ERR`,
  `XMO_UNKNOWN_PATH_ERR`, `ignore_unknown_paths` (§3.3).
- **Agent:** `tdd-rust-writer`.

### RT22 — Status mapping and lossy decode [PORT]

- **Build:** Map legacy 400 → `BadRequest`, 404 → `UnsupportedHost`, other non-200 → `Unknown`; map
  REST 401/403/404/400; decode a non-UTF-8 body with `from_utf8_lossy`.
- **Dev-steps:**
  - Red: write the status-table test and the invalid-UTF-8 fixture test.
  - Green: implement the mapping and the lossy decode.
  - Refactor: share one status table between legacy and REST with an explicit mode.
  - Validate: the replacement character is preserved, no panic.
- **Acceptance:** a status-table test asserts each variant; a body with an invalid UTF-8 byte
  decodes without panic and keeps the replacement character (`client.py:254-274,385-402`).
- **RFR-trace:** `RFR-25` — rows `transport status`, `REST status` (§3.3).
- **Agent:** `tdd-rust-writer`.

### RT23 — Session state machine [PORT]

- **Build:** `Session { id, nonce, request_id, mode, cookies }` with `0` before login, `-1` after
  legacy logout, empty nonce before login, and reset on invalid session; a REST session carries
  cookies and a legacy session does not.
- **Dev-steps:**
  - Red: write login, logout, invalid-session reset and REST-login transition tests.
  - Green: implement the transitions.
  - Refactor: no public mutable field; transitions are methods.
  - Validate: a legacy session's cookie map stays empty after a REST header is offered.
- **Acceptance:** state-transition tests cover login, logout, invalid-session reset and REST login;
  no field is public mutable (`DESIGN.md` §7; `client.py:97,583`).
- **RFR-trace:** `RFR-17`, `RFR-24` — rows `session state`, `XMO_INVALID_SESSION_ERR` (§3.2–§3.3).
- **Agent:** `tdd-rust-writer`.

### RT24 — Request-id and cnonce policy plus saltrouter compatibility [PORT]

- **Build:** Implement the python ranges (`request_id` from 0, `cnonce` 0..=499999) and the
  saltrouter mode (`cnonce` 0..=UINT_MAX, request-id wrap to 1, `persistent: "true"`,
  `priority: false`).
- **Dev-steps:**
  - Red: write boundary tests at 0, 499999, UINT_MAX and the wrap.
  - Green: implement both policies behind one compatibility flag.
  - Refactor: keep every range literal inside `auth.rs`.
  - Validate: the flag switches all three behaviours together.
- **Acceptance:** boundary tests cover 0, 499999, UINT_MAX and the wrap; the compatibility flag
  switches all three behaviours together; no range is hard-coded outside `auth.rs`
  (`client.py:151-157,294-305`; `sr_client.py:191-198`; `DESIGN.md` §4.4).
- **RFR-trace:** `RFR-15`, `RFR-16` — rows `Legacy logIn priority`, `Legacy logIn persistent`,
  `request id`, `cnonce` (§3.2).
- **Agent:** `tdd-rust-writer`.

### RT25 — Three-way retry policy [PORT]

- **Build:** `Full` (5 attempts on connector/OS/server-disconnected), `ConnectorOnly` (5 attempts,
  connector only) and `None` (1 attempt) with the oracle's exponential delays and no jitter.
- **Dev-steps:**
  - Red: write the attempt-count table test and the after-send non-retry test.
  - Green: implement the policy enum and the loop with an injected clock.
  - Refactor: one loop, policy decides the retryable set.
  - Validate: the test is instant (paused clock), no real sleep.
- **Acceptance:** a table test counts attempts per policy; a `ServerDisconnected` after send is not
  retried under `ConnectorOnly`; delays are injected by a clock trait (`client.py:232-251`;
  `DESIGN.md` §8).
- **RFR-trace:** `RFR-18` — rows `Full`, `ConnectorOnly`, `None` (§3.2).
- **Agent:** `tdd-rust-writer`.

### RT26 — Auth/session re-login layer [PORT]

- **Build:** On `Authentication`, `LoginRetry`, `LoginTimeout` or `InvalidSession`, re-login once and
  retry the call, wrapping the transport policy; a second failure propagates.
- **Dev-steps:**
  - Red: write the one-re-login-then-failure test and the zero-re-login success test.
  - Green: implement the wrapper.
  - Refactor: keep the layer outside the transport loop.
  - Validate: a reboot-shaped call never retries twice.
- **Acceptance:** tests prove one re-login + one retry, then failure; a successful call makes zero
  re-logins; the layer never retries a reboot twice (`client.py:653-663`).
- **RFR-trace:** `RFR-17`, `RFR-18` — rows `session state`, `Full`, `ConnectorOnly`, `None` (§3.2).
- **Agent:** `tdd-rust-writer`.

### RT27 — Request-pipeline contract suite [TEST]

- **Build:** Assemble the envelope, session, retry and error tests into one named suite in the gate;
  include a decoded-`req` golden with non-ASCII and a `session-id` integer check.
- **Dev-steps:**
  - Red: name the suite and make it fail before the pieces are wired.
  - Green: wire the existing tests into the suite.
  - Refactor: no duplicated fixtures; one golden per surface.
  - Validate: a deliberate rename of `auth-key` or `session-id` fails the suite.
- **Acceptance:** the suite fails on a deliberate rename of `auth-key` or `session-id`; it asserts
  the exact compact JSON with no spaces; it is not `#[ignore]`d and not feature-gated
  (`PARITY.md` §2.2–§2.3).
- **RFR-trace:** `RFR-14`, `RFR-15`, `RFR-16`, `RFR-17`, `RFR-18` — rows `Legacy envelope`, the two
  `logIn` divergences, `request id`, `cnonce`, `session state`, the three policies (§3.2).
- **Agent:** `tdd-rust-writer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-14` | RT27 | §3.2 `Legacy envelope` |
| `RFR-15` | RT24, RT27 | §3.2 `Legacy logIn priority`, `Legacy logIn persistent` |
| `RFR-16` | RT24, RT27 | §3.2 `request id`, `cnonce` |
| `RFR-17` | RT23, RT26, RT27 | §3.2 `session state` |
| `RFR-18` | RT25, RT26, RT27 | §3.2 `Full`, `ConnectorOnly`, `None` |
| `RFR-22` | RT20 | §3.3 four request-level descriptions + fallback |
| `RFR-23` | RT21 | §3.3 three action-level descriptions |
| `RFR-24` | RT20, RT23 | §3.3 `XMO_INVALID_SESSION_ERR` |
| `RFR-25` | RT22 | §3.3 `transport status`, `REST status` |
| `RFR-26` | RT21 | §3.3 `ignore_unknown_paths` |
| `RFR-27` | RT20 | §3.3 `AuthenticationException <: UnauthorizedException` |

## 4 TDD protocol

Test-first per task. Unit tests own the error table, session transitions, retry attempt counts and
range boundaries; integration tests own the transport-facing status mapping against the loopback fake
modem. Golden tests own the envelope (`req` compact JSON) and the session fields.

Fixture sourcing: `login_auth_error.json`, `login_invalid_session.json`, `login_retry_error.json`,
`xpath_invalid_path.json`, `xpath_unknown_path_error.json`, `xpaths_mixed_errors.json` from
`fixtures/python-sagemcom-api/`. Digest vectors are generated by a checked-in Python `hashlib`
script; the vector file records the command.

Negative/error matrix: four request-level descriptions; three action-level descriptions; the
invalid-session reset; 400/404/other legacy; 401/403/404/400 REST; non-UTF-8 body; `ConnectorOnly`
after-send non-retry; second-failure propagation; poisoned lock → `Protocol`.

Coverage: 90/90 line+branch per crate, non-zero count, only `src/main\.rs$` excluded. Report the
observed numbers and the executed test count in the PR body. A skipped retry test is a
`BLOCKING:`, not a pass — the reboot-shaped retry proof is the safety boundary.

## 5 CI updates

No new workflow and no new required context. The epic adds tests to the existing `unit` and
`integration` profiles; the `unit` count assert and the 90/90 `coverage` job now cover the error,
session and retry modules. `Gate success` remains the single required context.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for the decorator-retry and exception-driven
control-flow idioms (`source-inventory.md` §A7).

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
- **Branch / PR / merge gate** — `topic/re1-request-pipeline`, one PR per epic, squash-merge, delete
  the branch; required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: the workspace lint table from RT09 applies unchanged. Error types: one `thiserror`
enum; no `anyhow` in the library. Async boundary: the retry loop is async and awaits the injected
clock; the clock trait is the only test seam. Pin promotion: `backoff`-style behaviour is hand-coded,
not a new crate, unless the plan names one.

## 7 Validation required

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

Epic-specific assertions:

```sh
! rg -n '\.(unwrap|expect)\(' crates/sagemcom-api/src --glob '!**/tests.rs'
cargo nextest run -P integration --locked --no-fail-fast
```

Note: `#[expect(` lint attributes are not panic sites, so the pattern requires the leading `.`.

All must exit 0; the `rg` check must find no match. The PR body records the mutation check: rename
`auth-key` to `auth_key` in the envelope and confirm the contract suite fails; revert it.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT20–RT27 |

Sequential-writer rule: one writer at a time inside `sagemcom-api`. RT20 → RT21 → RT22 → RT23 →
RT24 → RT25 → RT26 → RT27 is the required order inside the crate; RT27 assembles tests only after
its pieces are green.

## 9 PR & merge

- Branch `topic/re1-request-pipeline`; one PR; squash-merge; delete the branch; never commit to
  `main`.
- PR body: each `RTnn` with its acceptance result; the `RFR-n` list with the `PARITY.md` §3.2/§3.3 row
  keys and the tier; the error-matrix table; the retry attempt counts; the observed coverage and test
  count; every `OPEN:` decision.
- Green-check: `Gate success` only. No merge on a skipped or red job.
- A row flips to `match` only in this PR if its named test is here and green; otherwise it stays
  `unverified` and is listed.

## 10 Deployment steps

No deployment. Repository artifacts land: `errors.rs` (RT20–RT22), `session.rs` (RT23), the
compatibility policy in `auth.rs` (RT24), `retry.rs` (RT25–RT26), the contract suite (RT27). The
`lib.rs` surface stays private until RE5's public-surface task.

## 11 Exit criteria

`RE1.P1` Exit:

- [ ] All request- and action-level rows in `PARITY.md` §3.3 have a named passing test.
- [ ] No error path uses `unwrap`/`expect`.
- [ ] The session test proves `id=-1`, `nonce=""`, `request_id` reset.

`RE1.P2` Exit:

- [ ] The three policies and the auth layer each have a named in-gate test.
- [ ] The reboot-shaped test asserts exactly one send.
- [ ] `PARITY.md` §3.2 retry rows are promotable (test in the gate, green, same PR).

Status line: `2026-12-06 — RT20–RT27 complete; RE1 PR pending (unit 227 / integration 29; 95.55% lines / 97.06% branches).`

## 12 Open questions & risks

**Open questions**

- `OPEN: saltrouter-compat surface — the plan requires one compatibility flag that switches
  request-id wrap, cnonce range and logIn fields (RT24), without naming whether it is a constructor
  parameter or a config field — options: a boolean on ClientConfig, or a separate `ApiMode`-style
  enum — evidence: PROJECTPLAN §4 RT24, DESIGN.md §4.4.` Fallback: one boolean on `ClientConfig`;
  record the choice and evidence in the PR.
- `OPEN: retry delay constants — the oracle's exponential delays are read at the pin
  (client.py:232-251) but the plan does not restate the numbers — options: transcribe the oracle's
  `backoff` parameters verbatim, or express them as a named constant table — evidence: client.py
  (pin), DESIGN.md §8.` Fallback: transcribe verbatim and cite the pin in the test name/comment.

**Risks**

- `R-7` a reboot is sent twice after a dropped connection — mitigation: RT25/RT26 assert
  `ConnectorOnly` never retries after send; RT27 makes the assertion part of the contract suite.
- `R-8` false green parity rows — mitigation: every row flips only with its green gate test in this
  PR; no `#[ignore]`.
- `R-2` REST status rows have no hardware evidence — mitigation: RT22 tests the mapping against the
  fake modem only; the REST rows stay `unverified`.
- `R-11` secrets leak through errors or logs — mitigation: error messages never interpolate the
  password, auth key or session id; a test asserts the redacted `Debug`.
