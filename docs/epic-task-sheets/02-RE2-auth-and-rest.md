# Epic task sheet — RE2 · Four-method auth, REST and AUTO

| Field | Value |
|---|---|
| Epic | `RE2` |
| Phase(s) | `RE2.P1`, `RE2.P2` |
| Milestone | `M2` |
| Size | L (7 tasks) |
| Owner role(s) | `tdd-rust-writer` |
| Status | `merged` |
| Topic branch | `topic/re2-auth-and-rest` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE2, §4 RE2, §4.0 (`RFR-2`, `RFR-10`–`RFR-13`, `RFR-19`–`RFR-21`); `PARITY.md` §3.1, §3.2, §7.3; `DESIGN.md` §4.3, §6, §7 |

## 1 Objective & outcome

An operator can log in against every firmware auth model — `MD5`, `MD5_NONCE`, `SHA512`, `NONE` —
in the oracle's probe order, and against REST `/api/v1` with the cookie policy, with
`ApiMode::AUTO` falling back legacy → REST only on the two oracle conditions and restoring legacy
state when REST also fails.

Exact ownership: `crates/sagemcom-api/src/auth.rs` (all four digest families, probe), `session.rs`
(REST cookie map), `client.rs` (`login`/`logout` REST path, `ApiMode`), and the fake-modem REST
endpoints used by the tests.

Non-goals: no typed REST parsers for device/home/hosts (RE3), no CLI auth commands (RE6), no daemon
auth (RE11). REST behaviour is proven against a fake modem only; hardware evidence is a carried
`BLOCKING:`.

## 2 Prerequisites & entry criteria

- `RE1.P2` Exit: request pipeline, error taxonomy, session and retry green.
- RT03's pyhumps result recorded (it does not block digests).
- `RE2.P2` entry: the owner's 2026-12-06 mock-only amendment covers the REST `BLOCKING:`; implement
  REST and AUTO mock-only and do not silently upgrade a REST row.
- Scope guards: no live modem in any test; no REST row `match` without hardware evidence or a
  recorded scope amendment; no cookie is persisted to disk.

## 3 Task breakdown

### RT28 — MD5 and MD5_NONCE digest families [PORT]

- **Build:** Implement both formulas including the hard-coded `0` field and the shared
  `_current_nonce`; MD5_NONCE uses the envelope cnonce, not a fresh value.
- **Dev-steps:**
  - Red: generate the `hashlib` vectors first and write failing digest tests.
  - Green: implement both formulas.
  - Refactor: one `hash()` helper with an algorithm parameter.
  - Validate: the MD5_NONCE branch is exercised with a non-`None` nonce.
- **Acceptance:** `hashlib` golden vectors match both; a test proves MD5_NONCE never takes the unused
  UINT_MAX branch; the digest is lowercase hex (`client.py:159-197`; `enums.py:10-13`).
- **RFR-trace:** `RFR-10`, `RFR-11` — rows `MD5`, `MD5_NONCE` (§3.2).
- **Agent:** `tdd-rust-writer`.

### RT29 — NONE passthrough and method dispatch [PORT]

- **Build:** `NONE` returns the composed input unchanged, plus a single dispatch over the four
  methods used by the envelope builder.
- **Dev-steps:**
  - Red: write the NONE vector and the dispatch table test.
  - Green: implement the passthrough and the dispatch.
  - Refactor: use a closed enum with an exhaustive dispatch, so an unknown method is
    unrepresentable and cannot panic.
  - Validate: each method is selected once in the dispatch test.
- **Acceptance:** the NONE vector equals the literal input; dispatch selects each method once; an
  unknown method is unrepresentable (`client.py:184-187`; `enums.py:6-14`).
- **Deviation:** the oracle's `EncryptionMethod` is a closed four-value enum (`enums.py:6-14`), and
  an unrecognised method falls through to passthrough (`client.py:184-187`); the target uses the
  same closed enum with an exhaustive dispatch, so an unknown value is unrepresentable and no
  runtime error is added.
- **RFR-trace:** `RFR-13` — row `NONE` (§3.2).
- **Agent:** `tdd-rust-writer`.

### RT30 — Encryption-method probe [PORT]

- **Build:** Implement MD5 → MD5_NONCE → SHA512, skip NONE, stop on `LoginRetry` (extending a
  lockout is harmful), reset the session after success; REST returns NONE.
- **Dev-steps:**
  - Red: write the probe-order and lockout tests (`PT test_encryption_method.py:11,23`).
  - Green: implement the probe over the dispatch.
  - Refactor: the probe returns the method and leaves a reset session.
  - Validate: a successful probe leaves `session_id=0, nonce="", request_id=-1`.
- **Acceptance:** probe-order and lockout tests name each call; a successful probe leaves
  `session_id=0, nonce="", request_id=-1`; a `LoginRetry` stops immediately
  (`client.py:594-640`).
- **RFR-trace:** `RFR-2` — row `get_encryption_method` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT31 — Auth golden-vector and probe suite [TEST]

- **Build:** Generate the four methods' vectors from Python `hashlib` in a checked-in script, assert
  them in Rust, and add the two probe-order tests.
- **Dev-steps:**
  - Red: the suite fails before the vectors are wired.
  - Green: wire the vector file and the probe tests.
  - Refactor: one vector per method per input class.
  - Validate: changing one password byte changes every digest.
- **Acceptance:** the suite is in the gate; changing one byte of a password changes every digest; the
  vector file records the Python command that produced it; no live modem is used.
- **RFR-trace:** `RFR-2`, `RFR-10`, `RFR-11`, `RFR-12`, `RFR-13` — rows `get_encryption_method`,
  `MD5`, `MD5_NONCE`, `SHA512`, `NONE`.
- **Agent:** `tdd-rust-writer`.

### RT32 — REST login/logout and explicit cookie map [PORT]

- **Build:** Post form `login`/`password` to `/api/v1/login`, absorb `Set-Cookie` even on an IP
  literal in REST mode, replay it, clear it on logout; legacy mode rejects the same header.
- **Dev-steps:**
  - Red: write the fake-modem cookie accept/reject tests and the 204/non-JSON cases.
  - Green: implement the REST login/logout and the cookie map.
  - Refactor: the cookie map lives in `Session`, never on disk.
  - Validate: a legacy session refuses the cookie.
- **Acceptance:** a fake-modem test asserts the cookie is accepted in REST and rejected in legacy; a
  204 returns `None`; a non-JSON 200 returns text (`client.py:100-127,404-411,575-578`;
  `DESIGN.md` §4.3).
- **RFR-trace:** `RFR-19`, `RFR-20` — rows `REST /api/v1`, `REST cookie policy` (§3.2).
- **Agent:** `tdd-rust-writer`.

### RT33 — `ApiMode::AUTO` fallback [PORT]

- **Build:** Try legacy first; fall back to REST only on `UnsupportedHost` or `Unknown`/`BadRequest`
  whose text contains `service unavailable` or `<html`; restore legacy state if REST also fails.
- **Dev-steps:**
  - Red: write four branch tests (fallback, no-fallback, REST-fail-restore, legacy-success).
  - Green: implement `AUTO`.
  - Refactor: one predicate decides fallback; no string matching outside it.
  - Validate: an authentication error never falls back.
- **Acceptance:** four branch tests pass; no fallback on an authentication error; `active_api_mode` is
  observable (`client.py:544-573`; `DESIGN.md` §7).
- **RFR-trace:** `RFR-21` — row `ApiMode::AUTO` (§3.2).
- **Agent:** `tdd-rust-writer`.

### RT34 — REST and AUTO contract suite [TEST]

- **Build:** Assert the six `/api/v1` request shapes as unit tests through the `Transport` seam; the
  merge gate is unit-only and `rest_request` is crate-private, so the suite does not extend the CLI
  fake modem. Keep the six-path requirement.
- **Dev-steps:**
  - Red: enumerate the six endpoints as failing unit tests.
  - Green: drive each request shape through the `Transport` seam.
  - Refactor: one fixture per endpoint, no duplicated JSON literals.
  - Validate: the suite passes with no network outside loopback.
- **Acceptance:** the suite passes without hardware; all six paths are asserted; a REST 401/404/400
  asserts the mapped error; the REST `BLOCKING:` status is recorded in `PARITY.md`, not silently
  upgraded.
- **Deviation:** the six request shapes are asserted as unit tests through the `Transport` seam (the
  merge gate is unit-only and `rest_request` is crate-private), not by extending the CLI fake modem.
- **RFR-trace:** `RFR-19`, `RFR-20`, `RFR-21` — rows `REST /api/v1`, `REST cookie policy`,
  `ApiMode::AUTO`.
- **Agent:** `tdd-rust-writer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-2` | RT30, RT31 | §3.1 `get_encryption_method` |
| `RFR-10` | RT28, RT31 | §3.2 `MD5` |
| `RFR-11` | RT28, RT31 | §3.2 `MD5_NONCE` |
| `RFR-12` | RT31 | §3.2 `SHA512` |
| `RFR-13` | RT29, RT31 | §3.2 `NONE` |
| `RFR-19` | RT32, RT34 | §3.2 `REST /api/v1` |
| `RFR-20` | RT32, RT34 | §3.2 `REST cookie policy` |
| `RFR-21` | RT33, RT34 | §3.2 `ApiMode::AUTO` |

## 4 TDD protocol

Unit tests own the digests, dispatch, probe order, cookie policy, AUTO predicate and the six REST
request shapes through the `Transport` seam. The merge gate is unit-only; `rest_request` is
crate-private, so the CLI fake modem is not extended. Golden vectors are generated by a
checked-in Python script from the pinned oracle environment; the vector file records the command and
the pin.

Fixture sourcing: `login_success.json`, `login_auth_error.json`, `login_retry_error.json` for the
probe; the REST endpoints use harness-generated JSON, not hand-copied fixtures. The REST capture, if
the operator provides one, is `kind: "live-readonly"` and redacted.

Negative/error matrix: `LoginRetry` stops the probe; `NONE` passthrough; unknown method unrepresentable (closed enum);
cookie rejected in legacy; 204 returns `None`; non-JSON 200 returns text; no AUTO fallback on auth
error; REST 401/403/404/400 mapped; REST failure restores legacy state.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded. The digest functions'
Kani harnesses stay in the nightly lane (`DESIGN.md` §15.2), not the merge gate. **Carried delta
(2026-12-06):** `CI-AND-RELEASE.md` §3 names `.github/workflows/kani.yml`, but the repository has
only `gate.yml`; the harnesses are deferred to RE15, which owns the lane. The merge-gate proof is
the `hashlib` vector suite plus the 90/90 coverage.

## 5 CI updates

No new workflow, no new required context. The `unit` and `integration` profiles grow; the existing
`coverage` job covers `auth.rs` and `session.rs`. `Gate success` remains the only required context.
Kani for the digest shape (`auth::hex_len`, `auth::md5_nonce_shape`) stays in the scheduled lane.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for exception-driven fallback.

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
- **Branch / PR / merge gate** — `topic/re2-auth-and-rest`, one PR per epic, squash-merge, delete the
  branch; required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: workspace lint table unchanged. Error types: typed variants for the four lockout/auth
errors. Async boundary: the probe is async and uses the injected RNG seam. Pin promotion: digest and
cookie crates are added exactly when first used.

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

Epic-specific:

```sh
! rg -n '\.(unwrap|expect)\(' crates/sagemcom-api/src --glob '!**/tests.rs'
```

All must exit 0; the `rg` check must find no match. REST tests use RT14's loopback harness; the PR
body states the loopback addresses used.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT28–RT34 |

Sequential-writer rule: one writer inside `sagemcom-api`. RT28 → RT29 → RT30 → RT31 is serial (the
probe depends on the digests); RT32 → RT33 → RT34 is serial (AUTO depends on the REST path).

## 9 PR & merge

- Branch `topic/re2-auth-and-rest`; one PR; squash-merge; delete the branch.
- PR body: each `RTnn` acceptance; the four digest vectors; the probe-order table; the AUTO branch
  table; the cookie accept/reject evidence; the REST `BLOCKING:` status verbatim; coverage and test
  count; every `OPEN:`.
- Green-check: `Gate success` only. A REST row does not flip to `match` on a fake-modem test; it
  stays `unverified` until hardware evidence or the recorded amendment.

## 10 Deployment steps

No deployment. Artifacts land: digest families and dispatch (`auth.rs`), probe (`auth.rs`), REST
login/logout and cookie map (`client.rs`, `session.rs`), AUTO (`client.rs`), fake-modem REST endpoints
(test support), the contract suite.

## 11 Exit criteria

`RE2.P1` Exit:

- [x] Four digest tests and two probe-order tests pass.
- [x] `NONE` is a passthrough.
- [x] The probe resets the session only after success.
- [x] A `LoginRetry` stops the probe immediately.

`RE2.P2` Exit:

- [x] REST and AUTO rows remain `unverified` with the rewritten blocker; the paths are implemented and unit proven under the owner's mock-only amendment.
- [x] The cookie test asserts both accept and reject cases.
- [x] No REST test needs hardware; the REST `BLOCKING:` is recorded, not silently closed.

Status line: `2026-12-06 — RE2 merged (PR #16, squash ed6da96); unit 284 / integration 29; 97.47% lines / 98.15% branches; REST rows unverified under the mock-only amendment.`

## 12 Open questions & risks

**Open questions**

- `OPEN: REST evidence route — the plan allows either an operator capture on REST firmware or a
  scope amendment excluding REST (PROJECTPLAN §1.4, PARITY.md §7.3) — options: capture, or amend
  scope with a recorded decision — evidence: PARITY.md §7.3, §8 item 3.` Fallback: RT34 completes
  the fake-modem suite and the epic stops at the `BLOCKING:` line before claiming a REST `match`.
  **Resolved 2026-12-06:** closed by the owner's mock-only amendment — REST and AUTO are implemented
  and unit proven; the rows stay `unverified`.
- `OPEN: AUTO fallback text — the oracle matches "service unavailable" and "<html" in the error
  text (client.py:544-573); case sensitivity is not restated in DESIGN.md §7 — evidence: client.py at
  the pin.` Fallback: match case-insensitively and record the choice; add a test for each trigger.
  **Resolved:** closed by matching case-insensitively; the oracle lower-cases the text
  (`client.py:550-552`).

**Risks**

- `R-2` REST has no hardware evidence and the cookie name is firmware-defined — mitigation: fake
  modem only; the `BLOCKING:` stays open; no `match` claim.
- `R-11` secrets leak through a cookie or fixture — mitigation: cookies live in memory only; gitleaks
  and the redaction checklist run on the PR.
- `R-4` pyhumps acronyms affect downstream models, not digests — mitigation: RT03's result is the only
  input to RE3; do not map fields from memory here.
- `R-8` false green — mitigation: a row flips only with its green gate test in this PR; REST rows
  cannot flip on synthesized data.
