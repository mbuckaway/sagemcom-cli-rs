> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE2 · Four-method auth, REST and AUTO

You are the executing agent for epic **`RE2`** of `sagemcom-cli-rs`. You own the complete
`EncryptionMethod` matrix (`MD5`, `MD5_NONCE`, `SHA512`, `NONE`), the probe order and lockout stop,
REST `/api/v1` login/logout and the IP-literal cookie policy, and `ApiMode::AUTO` legacy-first
fallback with legacy-state restore. Why it matters: login is the gate to every read and write, and
the probe order must never extend a lockout.

This prompt is 1:1 with `docs/epic-task-sheets/02-RE2-auth-and-rest.md`: same `RT28`–`RT34`, same
`RFR-n` traces, same gate. If they diverge, the sheet and the plan win.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for PR fixes;
90/90 line+branch non-zero never excluded; the pinned oracle is the only source of behaviour; no
agent reboots the modem.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §1.4 (the REST and pyhumps blockers), §2.2, §3 `RE2`, §4 `RE2`
   (RT28–RT34), §4.0 (`RFR-2`, `RFR-10`–`RFR-13`, `RFR-19`–`RFR-21`), §5.1.
3. `docs/ARCHITECTURE.md` — §7.1, §9 (ADR-003), §10 (REST risk).
4. `docs/DESIGN.md` — §4.3 (REST), §6 (authentication), §7 (session and API mode), §15.2 (Kani
   digests).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §2.2–§2.3, §3.1 `login`, `get_encryption_method`, §3.2 `MD5`, `MD5_NONCE`,
   `SHA512`, `NONE`, `REST /api/v1`, `REST cookie policy`, `ApiMode::AUTO`, §7.3 (REST blocker),
   §7.4.
7. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §5, §11.
8. Source-oracle files:
   - `vendor/python-sagemcom-api/sagemcom_api/client.py` (`:100-127` cookie policy, `:159-197`
     digests, `:404-411` REST paths, `:544-573` AUTO, `:575-640` logout/login/probe)
   - `vendor/python-sagemcom-api/sagemcom_api/enums.py` (`:10-13`)
   - `vendor/python-sagemcom-api/sagemcom_api/exceptions.py`
   - `vendor/saltrouter-cli/src/saltrouter_cli/client.py` (`:191-211`, `:213-235` login)
9. Source-oracle tests:
   - `vendor/python-sagemcom-api/tests/unit/test_encryption_method.py` (`:11`, `:23`)
   - `vendor/python-sagemcom-api/tests/unit/test_client_basic.py` (`:229`, `:258`, `:485`, `:504`,
     `:519`, `:536`, `:540`, REST block `:693-959`)
   - `vendor/python-sagemcom-api/tests/conftest.py`
10. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
11. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

## Mission

Deliver, in order:

1. **RT28** — MD5 and MD5_NONCE digests. Traces `RFR-10`, `RFR-11`. Acceptance: `hashlib` vectors
   match; MD5_NONCE uses the envelope cnonce; lowercase hex.
2. **RT29** — NONE passthrough and dispatch. Trace `RFR-13`. Acceptance: NONE equals the literal
   input; dispatch selects each method once; unknown method is unrepresentable (closed enum).
3. **RT30** — encryption-method probe. Trace `RFR-2`. The probe returns
   `Result<Option<EncryptionMethod>>`: `Some(EncryptionMethod::None)` for REST/AUTO detection and
   `None` when no legacy method matches; it includes the AUTO REST-detection branch. Acceptance:
   MD5 → MD5_NONCE → SHA512; skip NONE; `LoginRetry` stops; success leaves
   `session_id=0, nonce="", request_id=-1`.
4. **RT31** — auth golden-vector and probe suite. Traces `RFR-2`, `RFR-10`–`RFR-13`. Acceptance: in
   the gate; one password byte changes every digest; the vector file records the Python command.
5. **RT32** — REST login/logout and cookie map. Traces `RFR-19`, `RFR-20`. Acceptance: cookie
   accepted in REST, rejected in legacy; 204 → `None`; non-JSON 200 → text.
6. **RT33** — `ApiMode::AUTO`. Trace `RFR-21`. Acceptance: four branch tests; no fallback on auth
   error; `active_api_mode` observable.
7. **RT34** — REST and AUTO contract suite. Traces `RFR-19`–`RFR-21`. Acceptance: six endpoints; no
   hardware; the REST `BLOCKING:` recorded, not upgraded.

**Epic exit.** `RE2.P1`: four digest tests and two probe-order tests pass; NONE is a passthrough; the
probe resets only after success. `RE2.P2`: REST and AUTO rows remain `unverified` with the rewritten
blocker; the paths are implemented and unit proven under the owner's mock-only amendment; the cookie
test asserts accept and reject; no REST test needs hardware.

**Entry condition.** `RE1.P2` Exit. `RE2.P2` proceeds under the owner's 2026-12-06 mock-only
amendment; implement REST and AUTO mock-only and do not claim a REST `match`.

## Rules of engagement

- **Plan mode first.** Plan contents: RT28 → RT34 order; per task the failing test, files, acceptance
  command; the digest vector table; the AUTO branch table; the `OPEN:` list.
- **Topic branch:** `topic/re2-auth-and-rest`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** all `tdd-rust-writer`; serial inside `auth.rs` and `client.rs`.
- **Do not invent APIs.** Mirror the source: the four method names, `login`/`password` form fields,
  `Set-Cookie`, `/api/v1/login`, `/api/v1/logout`, `service unavailable`, `<html`, `active_api_mode`.
  Do not rename a wire-visible string.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide from the source and repo, record
  in the PR, update the contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report, never
  guess or stub. The REST evidence item is the carried blocker for this epic.
- **Reboot rule:** this epic touches no reboot path. If a REST test would need `/device/reboot`, it
  belongs to RE4 and is mock-only; do not add it here.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05` for
  coverage/Kani.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed `thiserror` errors; the four lockout/auth errors are distinct variants.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
  Digest crates are exact-pinned on first use; no OpenSSL-backed hashing.
- Clocks/crypto: RNG and clock are injected; digest vectors are reproducible; no `rand` inside a
  formula.
- TDD placement/naming: unit for digests/probe/dispatch; integration for the six REST endpoints.
  Names follow the plan's row where it names one (`api_login_sha512`, `api_encryption_probe_order`,
  `api_encryption_lockout_stops`).
- Security: password never logged; cookie never written to disk; `Debug` redacts.
- Copyright: standard header on every new file.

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
- **Branch / PR / merge gate** — `topic/re2-auth-and-rest`, one PR per epic, squash-merge, delete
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
```

All must exit 0. The PR body records the digest vectors and the loopback addresses used by the REST
tests.

## Definition of done

- All 7 tasks done with acceptance demonstrated.
- `get_encryption_method`, `MD5`, `MD5_NONCE`, `SHA512`, `NONE` rows are `match` with their named
  gate tests here; `REST /api/v1`, `REST cookie policy`, `ApiMode::AUTO` are `match` only with
  hardware evidence, otherwise `unverified` with the `BLOCKING:` restated.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- No `BLOCKING:` beyond the recorded REST contract; no `todo!()`; every `OPEN:` closed with evidence.
- `auth.rs` docs state the probe order and the lockout rule.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (`EncryptionMethod`, the probe, the
cookie map, `ApiMode`); parity evidence (four vectors, probe order, cookie cases, AUTO branches,
coverage, test count); the REST `BLOCKING:` status verbatim; `OPEN:` decisions; or the exact
`BLOCKING:` line and the last green commit SHA.
