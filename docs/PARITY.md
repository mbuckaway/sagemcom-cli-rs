# PARITY.md — frozen-oracle parity matrix and cutover gate

Status: implemented; the oracle gate remains **CLOSED** for the 13 unverified rows, and the daemon
self-spec gate has 43 of 44 rows `match` (the Kani row waits on the nightly lane). Owner:
interoperability engineer. Authority: the two pinned Python trees in `vendor/` and the frozen
fixtures in `fixtures/python-sagemcom-api/`.

This document is the cutover gate for `sagemcom-cli-rs`. A ported unit may flip from source to
target only when every in-scope row that covers it is `match` or a sanctioned `fixed`, with its
named test **in the gate** and green. A row that reads `unverified` or `mismatch` blocks cutover.
The workspace now contains the three crates and their gate tests; the matrix below records what is
promoted and what still blocks. The 1.3.0 configuration change rewrote the config rows for the one
`config.toml` (see `RD-11`); it did not change the API rows.

The daemon and its control plane have **no Python oracle**. They are a separate self-spec cutover
criterion (§6), not oracle rows, and they do not count toward the oracle totals.

---

## 0. How to read this document

### 0.1 Citation convention

Oracle claims cite `file:line` in the pinned trees. The trees are git-ignored; the pins in §1 make
the citations immutable. Short forms used in the tables:

| Short form | Real file | Pin |
|---|---|---|
| `client.py:N` | `vendor/python-sagemcom-api/sagemcom_api/client.py` | python-sagemcom-api `v1.6.0` = `3759c4c` |
| `models.py:N` | `vendor/python-sagemcom-api/sagemcom_api/models.py` | v1.6.0 |
| `enums.py:N` | `vendor/python-sagemcom-api/sagemcom_api/enums.py` | v1.6.0 |
| `const.py:N` | `vendor/python-sagemcom-api/sagemcom_api/const.py` | v1.6.0 |
| `exceptions.py:N` | `vendor/python-sagemcom-api/sagemcom_api/exceptions.py` | v1.6.0 |
| `action_error_exception_handler.py:N` | `vendor/python-sagemcom-api/sagemcom_api/action_error_exception_handler.py` | v1.6.0 |
| `PT <file>:<line>` | `vendor/python-sagemcom-api/tests/unit/<file>` | v1.6.0 |
| `PTC:<line>` | `vendor/python-sagemcom-api/tests/conftest.py:<line>` | v1.6.0 |
| `cli.py:N` | `vendor/saltrouter-cli/src/saltrouter_cli/cli.py` | saltrouter-cli `2a1303c` |
| `sr_client.py:N` | `vendor/saltrouter-cli/src/saltrouter_cli/client.py` | `2a1303c` |
| `output.py:N` | `vendor/saltrouter-cli/src/saltrouter_cli/output.py` | `2a1303c` |
| `config.py:N` | `vendor/saltrouter-cli/src/saltrouter_cli/config.py` | `2a1303c` |
| `ST:N` | `vendor/saltrouter-cli/tests/test_cli.py:N` | `2a1303c` |
| `SC:N` | `vendor/saltrouter-cli/tests/test_client.py:N` | `2a1303c` |
| `STC:N` | `vendor/saltrouter-cli/tests/conftest.py:N` | `2a1303c` |

The target paths are the module layout fixed by `DESIGN.md` §1 (`crates/sagemcom-api/src/*`,
`crates/sagemcom-cli/src/*`, `crates/sagemcom-daemon/src/*`). Target tests are named as
`-P <category>: <test>`, where `<category>` is one of the closed allowlist `unit`, `functional`,
`integration`, `smoke` (`rules/coding-guidelines.md`; `DESIGN.md` §15.1).

### 0.2 Evidence markers used in `rationale`

| Marker | Meaning |
|---|---|
| `[F]` | A committed fixture or an in-gate fake-modem test proves the exact output; the fixture or test is named. |
| `[F-live]` | A committed live-readonly fixture exists and is named (`kind: live-readonly`); it proves the shape, not an oracle source output. |
| `[T]` | The oracle's own test asserts the behaviour; the pinning test is named in `python_oracle`. |
| `[C]` | A read-only live capture — or, where no capture is possible, a captured/synthesized shape fixture marked `oracle: false` — is the evidence (login, getValue, WAN, logs, read-only host data). |
| `[D]` | A `--dry-run` action-shape capture is required; the capture sends nothing (`cli.py:129-133`). |
| `[S]` | A synthesised fixture is required; it is **not** an oracle output (used only for semantic parsing). |
| `[O]` | Operator-only; no agent may execute it against a live modem. |
| `[X]` | No fixture, no oracle test, and no capture route has been executed yet. |

A `[T]` marker is necessary but not sufficient for `match`: the **target** test must also be in the
gate and green. A row without both is `unverified`.

### 0.3 Row schema

Every oracle row uses the fixed columns:

`area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale`

- `contract` — the observable promise as input → output, naming the medium (wire JSON, stdout,
  stderr, exit code, file, model, message).
- `python_oracle` — `<file>:<line> <symbol>` plus the pinning test (`pin: ...`), or `pin: none`.
  A symbol with no asserting test is not an oracle; that is stated in the cell and the rationale.
- `rust_target` — the target symbol that must satisfy the contract.
- `rust_tests` — the gate test by name and category, never just a suite.
- `tier` — `byte` or `semantic` (§2.1).
- `status` — `match`, `fixed`, `mismatch`, or `unverified` (§2.3).
- `rationale` — evidence markers, fixture/source defects, and what is still missing.

No `RFR-n` register exists in this repo (`not found`), so this matrix does not invent an RFR
column; the plan's decisions are traced in `ARCHITECTURE.md` §11 and the row's `contract` is the
trace key.

---

## 1. Frozen oracle pin

### 1.1 Pin table

Source of record: `docs/PINS.md:11-16`. Both oracles are MIT-licensed. A changed pin is a parity
re-baseline, never a silent bump (`PINS.md:27`).

| Oracle | Repository | Ref | Pinned commit | Runtime | Exact dependencies | License | Captured |
|---|---|---|---|---|---|---|---|
| python-sagemcom-api | `https://github.com/iMicknl/python-sagemcom-api` | tag `v1.6.0` | `3759c4c7c9d17a7d104587655f59173128aa16d1` | Python `>=3.11` (`vendor/python-sagemcom-api/pyproject.toml:10`) | `aiohttp 3.14.5`, `pyhumps 3.8.0`, `backoff 2.2.1` (`uv.lock`) | MIT (© 2021 Mick Vleeshouwer) | 2026-12-05 |
| saltrouter-cli | `https://github.com/Flurin17/saltrouter-cli` | commit on `main` (no tags) | `2a1303c0e5c1b9fd779a87623be5ab954aae6255` | Python `>=3.14` (`vendor/saltrouter-cli/pyproject.toml:22`) | `click 8.5.0`, `httpx 0.28.1` (`uv.lock`) | MIT (© 2026 Flurin) | 2026-12-05 |

Host capture runtime: Python 3.15.2; rustc/cargo 1.100.1 (`docs/GROUND.md:11`). The toolchain is
not part of the oracle contract; it is recorded so a re-capture can be reproduced.

### 1.2 Contract snapshot

- `REQUIREMENTS.md`: **not found** in this repo. The frozen contract snapshot is therefore the two
  commit SHAs above plus the module SHA-256 values below; `docs/source-inventory.md` is the
  human-readable index of the same tree.
- Fixture root: `fixtures/python-sagemcom-api/` (`PINS.md:29-34`).
- Fixture manifest: `fixtures/python-sagemcom-api/manifest.json` exists and verifies 90 fixtures
  (11 oracle + 78 synthesized + 1 live-readonly; schema 1, both pins, per-fixture
  SHA-256/bytes/kind/capture/source assertion). §5.1 and §8 record the same.
- Source module hashes at the pin (SHA-256, computed 2026-12-05):

| Module | SHA-256 |
|---|---|
| `sagemcom_api/__init__.py` | `972899f8d2c862871f5bd1b11eaa1fdbf4b07fd37b92052254804c1709f24cf9` |
| `sagemcom_api/action_error_exception_handler.py` | `82cebe2cb8023b2c03fe6ad40ca127cd642d7cfe0de85835daef0dc9e1c4cd33` |
| `sagemcom_api/client.py` | `4a04d941b5ea811357b4548d76611febc36b390f315659c1c7f0ac8bb464e31b` |
| `sagemcom_api/const.py` | `761cbe5ef51f9b3493e3403903666ef6a02612f6d19ff0c9ca6f2c418862cbb0` |
| `sagemcom_api/enums.py` | `be3e99d4bcd4c1366c6b6e2e825002a0cb144dbf6e24807a1c70de289be64e4b` |
| `sagemcom_api/exceptions.py` | `0b255b6780f26f1fe9ce970bb4873c20e3e360caa1cd299dfdbac90d24aa2598` |
| `sagemcom_api/models.py` | `cd1c6ca74abe614c1663f0072bb6d0e3ce41a530cb90f2b8981e90ec23da68d5` |
| `saltrouter_cli/__init__.py` | `81c4eaf11555b617f0c0476b57c3c899f6e5aa30f580c9ea5106df12ffb8293a` |
| `saltrouter_cli/__main__.py` | `6d8b7d7846a845059d7a3107143f11131f63c5511d669b44085b15ec5e3d2279` |
| `saltrouter_cli/cli.py` | `dd53fc0bf914af779a3d889c7dd0983c58d4027c7b5151987bd952f1f37006d5` |
| `saltrouter_cli/client.py` | `693314a2bdc1fe368b5c49c52d0f9d01b2d17ede94b02428bf5eec9e64ad5109` |
| `saltrouter_cli/config.py` | `96faea46c18f00d8cd0a5eb0fc36afcdc19b225596a2b0f837c82a730d5d6586` |
| `saltrouter_cli/output.py` | `00f0cf6245e9414722a37853c828279030b8d26c6e4c9e468e7035b3405d9da4` |

Re-sync:

```sh
git -C vendor/python-sagemcom-api fetch --tags
git -C vendor/python-sagemcom-api checkout 3759c4c7c9d17a7d104587655f59173128aa16d1
git -C vendor/saltrouter-cli fetch
git -C vendor/saltrouter-cli checkout 2a1303c0e5c1b9fd779a87623be5ab954aae6255
```

Before any capture, verify `git -C vendor/python-sagemcom-api describe --tags --exact-match` is
`v1.6.0`, both `rev-parse HEAD` values match the table, and `git status --porcelain` is empty.

---

## 2. Tiers, statuses, and the byte gate

### 2.1 Tier vocabulary

- **`byte`** — the contract is exact equality of the bytes or values it names: the decoded `req`
  form value (compact JSON), a digest hex string, exact stdout bytes plus the trailing newline,
  exact stderr bytes plus the newline, or an exact integer exit code. The target test compares the
  committed fixture or captured transcript byte-for-byte, not by parsed shape.
- **`semantic`** — the contract is structural/behavioural equality: the same fields with the same
  values after parsing, the same probe order, the same error variant, the same exit-code mapping,
  or the same model. Field order, whitespace, and Python-specific formatting are not asserted.

`byte` is the highest proof and is claimed only where §2.2 holds. A `semantic` row is a recorded
tier decision, not an accidental downgrade; the rationale names the condition that failed.

### 2.2 The three byte conditions

A `byte` row requires **all three** of the following. If any is unproven, the row is `semantic`
with the reason in `rationale`; a byte gate is never silently downgraded.

1. **Float formatting matches Python `json.dumps`.** Python serialises floats with
   `float.__repr__` (shortest round-trip). Rust `serde_json` uses `ryu`; exponent spelling and
   integer-valued floats can differ (`1e+20` vs `1e20`, `1.0` vs `1`). The oracle's compact
   serialisation is `json.dumps(..., separators=(",", ":"))` (`client.py:310`, `sr_client.py:208`,
   `output.py:118`). Open item: `DESIGN.md:1142` (§17.8). A byte fixture must include a float
   **if the surface can emit one** and assert the exact spelling; a float-free surface states that
   condition (a) is vacuous. If the spelling cannot be proven, the row is `semantic`.
2. **Key ordering matches Python insertion order.** Python dicts preserve insertion order, and the
   oracle builds output dicts in a fixed literal order (`cli.py:890-916`, `output.py:15-18`). The
   Rust side must enable `serde_json/preserve_order` and must not sort keys (`DESIGN.md:96`,
   `DESIGN.md:350-352`). Action and envelope order is part of the wire contract
   (`client.py:299-308`, `sr_client.py:198-207`).
3. **Per-stream `ensure_ascii` matches.** The oracle is asymmetric:
   - stdout JSON (`json`, `jsonl`, `pretty`) uses `ensure_ascii=False`
     (`output.py:98`, `output.py:101`, `output.py:118`);
   - stderr error JSON uses `json.dumps` defaults, so `ensure_ascii=True` (`output.py:141-142`);
   - the legacy wire `req` body uses `json.dumps` defaults, so `ensure_ascii=True`
     (`client.py:310`, `sr_client.py:208`).

   A target that uses one escaping mode for all three streams fails byte parity even when the
   parsed data is identical. Tests must include a non-ASCII value on each stream.

Exit codes are integer equality and are `byte` even though the three JSON conditions do not apply;
the rationale says so. The same applies to a digest hex string and to a non-JSON scalar: where the
contract is not JSON, the three conditions are vacuous and exact equality is the whole proof. Where
the contract *is* JSON, all three conditions must be proven; the rationale names the fixture that
proves them or the condition that is still open.

### 2.3 Status vocabulary

| Status | Meaning | Blocks cutover? |
|---|---|---|
| `match` | The named target test passes against the committed oracle fixture at the declared tier, and the test runs in the CI unit gate (`-P unit`) **or** in a local release gate (`-P functional`/`-P integration`, run before a tag per `CI-AND-RELEASE.md` §4.9). The test is not `#[ignore]`d, filtered, feature-gated off, or excluded from its gate. | No |
| `fixed` | A deliberate divergence: an `RD-n`, a divergence entry, a target regression test in the gate, and the source defect/decision recorded (§7.1). | No, if complete |
| `mismatch` | Observed divergence with no sanctioned decision. | **Yes** |
| `unverified` | No committed fixture plus a named test in its gate (CI unit or a local release gate), or the named test is not green. | **Yes** |

A row is never parked `unverified` "for later": it gets a fixture and a gate test, or it becomes a
named exclusion with a reason (§7.2). A `match` written ahead of a green gate test is a false green.

### 2.4 Tier and status of the matrix today

| | Count |
|---|---:|
| Oracle rows | 156 |
| `match` | 137 |
| `fixed` | 6 |
| `mismatch` | 0 |
| `unverified` | **13** |
| CLI leaf commands | 70 |
| CLI groups | 10 |
| API public methods | 15 |
| Committed fixtures | 90 |
| Fixtures with an asserting source test | 9 |
| Daemon self-spec rows (separate gate) | 44 |

The counts are repeated per matrix in its `Total` row and summed in §8. The target-only CLI TLS row (§4.4) is not an oracle row and is excluded from every count above. The daemon self-spec rows are a separate gate: after the 1.3.0 configuration change they stand at 43 `match` / 1 `unverified` of 44 (14 config + 5 ladder + 6 policy + 8 control + 6 CLI + 5 service) and change none of the oracle counts above.

RE0 (RT11A–RT16), RE1 (RT23–RT27) and RE2 (RT28–RT34) promoted 29 oracle rows on 2026-12-06; RE3
(RT35–RT45) promoted a further eight (seven `match`, `SpeedTestResult` `fixed`); RE4 (RT46–RT52)
promoted `get_speed_test_results` to `fixed`, taking the totals to 36 `match` and 2 `fixed`. RE5
(RT53–RT59) promoted eleven of the twelve §4.5 rows: ten `match` and `request(actions)` `fixed` under
`RD-8`; the `rpc` row stays `unverified` until RE8's `run_rpc`. RE6 (RT60–RT66) promoted fourteen
rows: the eleven §4.4 output/exit/flag rows to `match`, the session cache to `fixed` under
`RD-2`, and the two §4.2 session commands (`login`, `logout`) to `match`. RE7 (RT67–RT79) promoted
43 rows on 2026-12-07: the ten §4.1 groups, the 16 top-level read leaves and the 17 §4.3 read
leaves. `paths` is recorded as `fixed` under `RD-9` rather than `match`: the catalog is not bundled,
so the row's contract narrows to the typed refusal (exit 4). Every flipped row names an in-gate
test; the CLI read fixtures are synthesized and each row records `oracle: false`.
RE8 (RT80–RT89) promoted 37 rows on 2026-12-08: the five §4.2 write leaves, 29 of the 30
§4.3 write leaves, the two §4.4 write gates and the §4.5 `rpc` row. `system reboot` stays `unverified`
because only its mocked test exists; the live reboot is operator-only and deferred until all epics
are complete and the operator is onsite (§5.5, §7.3). Every flipped row names an in-gate test; the
write fixtures are synthesized `--dry-run` action shapes (`[D]`, `oracle: false`). The totals at
that point were 138 `match`, 5 `fixed` and 13 `unverified` (12 API rows and `system reboot`). Each
row's named tests run in the `-P unit` or declared `-P functional` gate and are green in its epic PR.
The 1.3.0 configuration change later moved the §4.4 config row from `match` to `fixed` under `RD-11`,
so the current oracle total is 137 `match` + 6 `fixed` + 0 `mismatch` + 13 `unverified`.
RE10 (RT95–RT100) flipped 18 daemon self-spec rows on 2026-12-08 — the 13 §6.1 config rows and the
5 §6.2 ladder rows — so the separate daemon matrix stood at 18 `match` / 0 `fixed` / 0 `mismatch` /
22 `unverified` of 40 (40 = 13 + 5 + 5 policy + 8 control + 6 CLI + 3 service). That total is a §6
gate, not an oracle row: the oracle matrix was then 156 rows (138 `match` + 5 `fixed` +
0 `mismatch` + 13 `unverified`).
RE11 promoted the §6.3 policy rows it could prove plus the manual-reboot row, RE12 promoted all
eight §6.4 control rows, RE9 promoted the six §6.5 CLI rows, and RE13 promoted the two §6.6 service
rows on 2026-12-09. The out-of-plan periodic-reboot work added one §6.1 config row and one §6.3
policy row on 2026-12-11 (`daemon.scheduled_reboot_secs`), the weekly-schedule work added two §6.1
config rows on 2026-12-11 (`daemon.scheduled_reboot_weekday`/`_time`), the post-RE15
observability/delivery change added the fourth §6.6 `start` row, and the rate-limit/stuck work
added two §6.1 config rows (`daemon.api_min_interval_ms`, `daemon.stuck_modem_cooldown_secs`) on
2026-12-11. The 1.2.1 macOS Local Network work added the two §6.6 authorize rows. The daemon matrix
after the 1.3.0 configuration change is 43 `match` / 0 `fixed` / 0 `mismatch` / 1 `unverified` of 44
(44 = 14 config + 5 ladder + 6 policy + 8 control + 6 CLI + 5 service; the one `unverified` row is
policy-Kani). §6.1 now tracks the 14 keys that the code validates; the old
`daemon.api_min_interval_ms`, stuck-cooldown and weekly rows are no longer separate gate rows (the
settings remain in the schema, and the old `sagemcom-daemon init` row is gone because the file is
created by `sagemcom config init`).

---

## 3. Parity matrix — `python-sagemcom-api` (the API)

Citation base: `client.py`, `models.py`, `enums.py`, `const.py`, `exceptions.py`,
`action_error_exception_handler.py` at `v1.6.0`. Every row's `rust_target` is in
`crates/sagemcom-api/src/`.

### 3.1 Public methods

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| api | client | `login(host,user,pass,method)` → session `{id,nonce}`; legacy one `logIn` action with `priority: true`; REST `POST /api/v1/login`; `AUTO` legacy-first then REST fallback | `client.py:555 login`; pin: `PT test_client_basic.py:229 test_login_success`; `:258 test_login_authentication_error`; `:347 test_login_with_preconfigured_fixture` | `client.rs::Client::login` | `-P unit: api_login_sha512` | byte | unverified | `[F]` `login_success`, `login_auth_error`; `[C]` REST login needs hardware; `AUTO` fallback mocked (`client.py:544-573`). The legacy half is mock-proven by `api_login_sha512`; a fake-modem login test is not yet written. |
| api | client | `logout()` → legacy `logOut` action (no xpath) or `POST /api/v1/logout`; legacy session becomes `session_id=-1`, `nonce=""`, `request_id=-1` | `client.py:575 logout`; pin: REST endpoint asserted `PT test_client_basic.py:536`; legacy `logOut` unasserted | `client.rs::Client::logout` | `-P unit: api_logout_legacy`; `-P unit: rest_logout_posts_underscore_and_clears` | byte | unverified | `[F]` `login_success` for session; `[C]` legacy `logOut` action shape; no direct legacy test. The legacy method is owned by RT13; the REST path by RT32 (`RFR-1`). |
| api | auth | `get_encryption_method()` → `EncryptionMethod` or `None`; probes `MD5 → MD5_NONCE → SHA512`, skips `NONE`, stops on lockout; REST returns `NONE`; resets session after success | `client.py:594`; pin: `PT test_encryption_method.py:11 test_detection_stops_when_router_locks_login`, `:23 test_detection_moves_on_after_authentication_error`; `PT test_client_basic.py:485`, `:504`, `:519`, `:540` | `client.rs::detect_encryption_method` | `-P unit: api_encryption_probe_order`; `-P unit: api_encryption_lockout_stops`; `-P unit: api_encryption_probe_no_match_returns_none`; `-P unit: api_encryption_probe_auto_detects_rest` | semantic | match | Probe order and stop condition are behaviour; digest bytes are covered by the auth rows. `LoginRetryErrorException` is not caught in the loop, so it propagates and stops probing (`client.py:623-630`). RE2 RT31 promotes this row: the probe order, the lockout stop, the no-match `None` and the AUTO→REST detection are asserted; `api_encryption_probe_resets_session` also pins the post-success reset and `api_encryption_probe_rest_returns_none` the REST `NONE`. |
| api | client | `get_value_by_xpath(xpath)` → JSON value; one `getValue` action, id 0; xpath percent-encoded with safe set `/=[]'@"` | `client.py:642`; pin: `PT test_client_basic.py:285 test_get_value_by_xpath_url_encoding`; `:997`, `:1015`, `:1034`; `PT test_request_retries.py:87` | `client.rs::get_value_by_xpath` | `-P unit: get_value_by_xpath_reserved_byte_encoding`; `-P unit: get_value_by_xpath_replays_xpath_value`; `-P unit: test_xpath_percent_encoding_uses_oracle_safe_set`; `-P functional: walking_skeleton_get_roundtrip` | byte | match | `[F]` `xpath_value`, `xpath_invalid_path`, `xpath_unknown_path_error`; the url-encoding test's own comment admits it does not assert the encoding (`PT test_client_basic.py:309-311`), so the harness must. RE0 RT13 promotes this row on the safe-set expectation authored from the oracle at `client.py:678`; RE3 RT35 adds the committed `xpath_value` replay and the reserved-byte encoding test, both in the `-P unit` gate. |
| api | client | `get_values_by_xpaths({key: xpath})` → `{key: value}`; one `getValue` action per entry, ids in input order; per-action unknown-path suppression | `client.py:664`; pin: `PT test_client_basic.py:1056`, `:1083`, `:1172` | `client.rs::get_values_by_xpaths` | `-P unit: get_values_by_xpaths_mixed_errors` | byte | match | `[F]` `xpaths_mixed_errors`; action order must follow the input map, and `zip(..., strict=True)` requires equal lengths (`client.py:685-686`). RE3 RT36 promotes this row: the mixed-error reply returns the good values and suppresses the unknown path, and the action ids follow input order. |
| api | client | `set_value_by_xpath(xpath, value)` → reply; one `setValue` action; `parameters.value = str(value)` | `client.py:690`; pin: `PT test_client_basic.py:1236 test_set_value_by_xpath_still_raises_action_errors` | `client.rs::set_value_by_xpath` | `-P unit: set_value_coercion_table`; `-P unit: set_value_by_xpath_posts_one_action` | semantic | match | `[D]` action shape; no oracle fixture. Float condition (a) applies when the value is a float; the coercion table includes one, plus the empty, multi-byte and `i64` extremes. `set_value_by_xpath_posts_one_action` pins the singular entry point: one `setValue` action, id 0, the coerced value. RE3 RT37 promotes this row; the tier drops from `byte` to `semantic` because the float spelling is unproven (`PARITY.md` §7.3 `BLOCKING: byte float formatting is unproven`), so the coercion table asserts the spelling without a byte claim. |
| api | client | `set_values_by_xpaths({xpath: value})` → reply; one `setValue` action per entry, ids in input order; `str(value)` | `client.py:710`; pin: none direct; covered by `PT test_client_basic.py:1236` | `client.rs::set_values_by_xpaths` | `-P unit: set_values_action_order` | semantic | match | `[D]` action order and `str()` coercion; no direct oracle test. RE3 RT37 promotes this row; the tier drops from `byte` to `semantic` for the same unproven float spelling (`PARITY.md` §7.3 `BLOCKING: byte float formatting is unproven`), and the test asserts the action order with the coercion table. |
| api | client | `get_device_info()` → `DeviceInfo`; legacy aggregate `Device/DeviceInfo` with per-leaf fallback and `mac_address` required; REST `GET /api/v1/device` | `client.py:743`; pin: `PT test_client_basic.py:1108 test_get_device_info_falls_back_when_aggregate_path_unknown`, `:1255 test_get_device_info_fallback_requires_mac_address`; REST `:636`, `:659` | `client.rs::get_device_info` | `-P unit: device_info_aggregate_fixture`; `-P unit: device_info_fallback_partial` | semantic | match | `[F]` `device_info_fallback_partial`; `[F]` `device_info` is committed but **no source test asserts it** (`PTC:56` defines it, unused). RE3 RT42 promotes this row: the committed aggregate reply parses into `DeviceInfo`, the partial fallback fills the readable leaves, and a missing MAC fails; the REST `GET /api/v1/device` path is asserted mock-only and stays under the §7.3 REST blocker. |
| api | client | `get_hosts(only_active=false)` → `[Device]`; legacy `Device/Hosts/Hosts` with `capability-flags.interface`; REST `/api/v1/home` then `/api/v1/hosts` | `client.py:805`; pin: REST tests `PT test_client_basic.py:693`, `:764`, `:819`, `:873`, `:890`, `:915`, `:934`; legacy `get_hosts` unasserted | `client.rs::get_hosts` | `-P unit: hosts_fixture` | semantic | match | `[F]` `hosts` is committed but **no source test asserts it** (`PTC:62`, unused). RE3 RT43 promotes this row: the committed host list parses into `Device`, the active filter keeps only active hosts, and the REST `/api/v1/home` shape falls back to `/api/v1/hosts`; the REST half stays under the §7.3 mock-only blocker. |
| api | client | `get_port_mappings()` → `[PortMapping]`; legacy `Device/NAT/PortMappings` | `client.py:847`; pin: **none** (no fixture, no test; `source-inventory.md:53`) | `client.rs::get_port_mappings` | `-P unit: port_mappings_synthetic` | semantic | unverified | `[S]` synthesized only; the model has 19 fields and **no `remote_host`** (`models.py:135-153`), so the typed API drops `RemoteHost`; operator capture required for oracle evidence. RE3 RT43 leaves the row `unverified`: the synthesized reply parses, but no oracle output exists. |
| api | client | `get_logs()` → log text; one `getVendorLogDownloadURI` action, then a second `GET` of the returned URI outside the envelope | `client.py:866`; pin: **none** | `client.rs::get_logs` | `-P unit: api_logs_uri_shape`; `-P unit: api_logs_fixture_is_redacted`; `-P unit: api_logs_second_get_non_200_returns_text`; `-P integration: api_logs_second_get` | semantic | unverified | `[S]` redacted shape synthesized; no live capture; log text is timestamped and non-deterministic; the second `GET` has no status check (`client.py:878-880`), so the body is returned for every status. RE4 returns `NotSupportedInRest` in REST mode where the oracle would post legacy (`RD-6`), and rejects a non-origin-relative log URI where the oracle concatenates blindly (`RD-7`). |
| api | client | `reboot()` → accepted reply; legacy `reboot` on `Device` with `{"source":"GUI"}`, `idempotent=false`; REST `POST /api/v1/device/reboot` | `client.py:882`; pin: `PT test_request_retries.py:74 test_non_idempotent_action_is_not_resent_after_disconnect`; `PT test_client_basic.py:959 test_reboot_rest_mode`, `:1274` | `client.rs::reboot` | `-P unit: api_reboot_action`; `-P unit: api_reboot_connector_only`; `-P unit: api_reboot_rest`; `-P unit: api_reboot_post_send_io_not_resent`; `-P unit: api_reboot_rest_post_send_io_not_resent` | byte | unverified | `[D]` action shape; `[O]` live reboot is operator-only; `ServerDisconnectedError` after send is not retried (`client.py:241-251`); RD-4 refuses the resend after a disconnect. `ConnectorOnly` is distinguished by the Io-after-send tests, not by the connect-only tests. |
| api | client | `run_speed_test(block_traffic=false)` → reply; `speedTestClient` on `Device/IP/Diagnostics/SpeedTest` with `{"BlockTraffic": bool}`, `idempotent=false` | `client.py:899`; pin: `PT test_request_retries.py:74`; `PT test_client_basic.py:1274` | `client.rs::run_speed_test` | `-P unit: api_speedtest_action`; `-P unit: api_speedtest_connector_only`; `-P unit: api_speedtest_post_send_io_not_resent` | byte | unverified | `[D]` action shape; a live speed test blocks traffic, so it is operator-only. RE4 returns `NotSupportedInRest` in REST mode; the oracle posts legacy unconditionally (`RD-6`). |
| api | client | `get_speed_test_results()` → `[SpeedTestResult]`; parse `speed_test.history` comma-separated lists; empty history → `[]` | `client.py:911`; pin: **none** | `client.rs::get_speed_test_results` | `-P unit: api_speedtest_results_synthetic`; `-P unit: api_speedtest_empty_history`; `-P unit: api_speedtest_missing_history` | semantic | fixed | `[S]` synthesized; source defect `RD-1` (`bool("false")` is true at `models.py:186`); the oracle timestamp is host-TZ dependent (`models.py:185`), so the target uses an explicit offset (`RD-3`). RE4 returns a typed `Protocol` error when `speed_test.history` is missing, where the oracle raises an uncaught `KeyError` (`RD-5`). |
| api | client | `get_wan_status()` → `WanStatus` from `Device/IP/Interfaces/Interface[Alias="IP_DATA"]` | **NOT FOUND** in python-sagemcom-api; secondary oracle `cli.py:880-917` (`wan`); pin: none | `client.rs::get_wan_status`; `models.rs::WanStatus` | `-P unit: api_wan_status_fixture`; `-P unit: api_wan_status_unknown_leaf_is_none`; `daemon_wan_step` (RE10-owned, not yet written) | semantic | unverified | `[F-live]` committed `wan_ip_data.json` (`kind: live-readonly`); the xpath set is closed by `cli.py:892-916` and the live capture (`DESIGN.md` §5.2, §17.2); no typed oracle method exists. RE4 implements the legacy read only and returns `NotSupportedInRest` in REST (`RD-6`), and `None` for unknown leaves. |
| **Total** | **15 methods** | — | — | — | — | — | **7 match / 1 fixed / 7 unverified** | The API is not cut over until every method row is green and the REST evidence gap in §7.3 is resolved or excluded. RE3 RT36–RT43 promoted five rows; RE4 RT46–RT51 keeps `reboot`, `run_speed_test`, `get_logs` and `get_wan_status` `unverified` (shape/synthesized/live-readonly) and promotes `get_speed_test_results` to `fixed` on its RD-1/RD-3/RD-5 tests. |

### 3.2 Auth, envelope, session, retry

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| api | auth | `MD5`: `hash=md5(value)`; `credential=md5(user:server_nonce:hash(pass))`; `auth-key=md5(credential:request_id:cnonce:JSON:/cgi/json-req)` | `client.py:172-197`; `enums.py:10-13`; pin: **none asserts the digest bytes**; `PTC:154 mock_client_md5` only uses MD5 | `auth.rs::digest_md5` | `-P unit: test_auth_md5_known_vector` | byte | match | No source test validates the MD5 auth key; the target test asserts a known vector computed from `hashlib` instead. RE2 RT28 promotes this row: the credential and auth-key chain are pinned by `test_auth_md5_known_vector`. |
| api | auth | `MD5_NONCE`: effective `auth-key = md5(md5(user::md5(pass)):0:<cnonce>:JSON:/cgi/json-req)`; `__generate_hash` ignores its input for this method | `client.py:159-170`, `:184-185`; `enums.py:12`; pin: **none**; `PTC:190 mock_client_md5_nonce` only uses the method | `auth.rs::digest_md5_nonce` | `-P unit: test_auth_md5_nonce_known_vector` | byte | match | The `0` is a hard-coded field, not the request id (`client.py:166-170`); the nonce is the same `_current_nonce` as the envelope cnonce. RE2 RT28 promotes this row: the known vector is the full composed value, which is also the credential because the method ignores its input. |
| api | auth | `SHA512`: `hash=sha512(value)`; `credential=sha512(user:server_nonce:hash(pass))`; `auth-key=sha512(credential:request_id:cnonce:JSON:/cgi/json-req)` | `client.py:172-197`; pin: `STC:63-66` validates the SHA512 `auth-key` on the fake router; `SC:8 test_login_and_get` | `auth.rs::sha512_hex` | `-P unit: test_auth_sha512_known_vector` | byte | match | This is the live-tested Salt Fiber Box path (`PINS.md:47`). RE0 RT12 promotes this row: the vector is generated from the oracle formula (no oracle test supplies one), and the digest chain is proven. |
| api | auth | `NONE`: `__generate_hash` returns the input unchanged; the `auth-key` is the composed `credential:request_id:cnonce:JSON:/cgi/json-req` string, not a hash | `client.py:187`, `:189-197`; pin: **none** | `auth.rs::digest_none` | `-P unit: test_auth_none_passthrough` | byte | match | REST firmware returns `NONE` (`client.py:601-603`); the target must not hash the composed string in this mode. RE2 RT29 promotes this row: the passthrough is asserted unchanged. |
| api | wire | Legacy envelope `{"request":{"id","session-id","priority","actions","cnonce","auth-key"}}`, compact JSON in form field `req` | `client.py:297-310`; `sr_client.py:198-208`; pin: `PT test_client_basic.py:229` (login request parsed); `SC:8`; `SC:34` request ids | `action.rs::Envelope`; `action.rs::WireAction` | `-P unit: test_wire_envelope_compact_matches_oracle`; `-P unit: legacy_envelope_contract`; `-P functional: walking_skeleton_get_roundtrip` | byte | match | `session-id` is an int (`client.py:302`); `priority` is `false` for normal requests (`client.py:303`); action ids are assigned at send (`sr_client.py:201-203`). RE0 RT12 promotes this row: the compact envelope matches the oracle and the walking skeleton round-trips it; `WireAction` moves to `action.rs` in RE1. RE1 RT27 adds `legacy_envelope_contract` to the gate. |
| api | wire | Legacy `logIn` `priority` is `true` in python-sagemcom-api but `false` in saltrouter-cli | `client.py:351` (`__api_request_async([actions], True)`); `sr_client.py:202` (`"priority": False`); pin: **none asserts `priority`** | `client.rs::legacy_login`; `ClientConfig::saltrouter_compat` | `-P unit: api_login_priority_true`; `-P unit: saltrouter_login_priority_false` | byte | match | A single shared envelope builder must switch this flag by mode; the fake routers parse but do not assert it. RE1 RT24 promotes this row: both modes assert the flag on the parsed `req`. |
| api | wire | Legacy `logIn` `persistent` is boolean `true` in python-sagemcom-api but the string `"true"` in saltrouter-cli | `client.py:331`; `sr_client.py:220-223`; pin: `SC:8` (login succeeds; type not asserted) | `client.rs::legacy_login`; `ClientConfig::saltrouter_compat` | `-P unit: api_login_persistent_bool`; `-P unit: saltrouter_login_persistent_string` | byte | match | A JSON `true` vs `"true"` difference is byte-visible on the wire; the saltrouter fake router only checks the auth key. RE1 RT24 promotes this row: both modes assert the JSON type on the parsed `req`. |
| api | session | request id: first `0`; python pre-increments from `-1`, no wrap; saltrouter post-increments from `0`, wraps to `1` at `UINT_MAX` | `client.py:98`, `:155-157`, `:293`; `sr_client.py:191-194`; pin: `SC:34 test_request_ids_increment` | `session.rs::Session` | `-P unit: request_id_first_zero`; `-P unit: request_id_wrap_saltrouter` | semantic | match | The two oracles agree on the first value and differ on wrap; the mode switch is explicit (`DESIGN.md:301-302`). RE1 RT24 promotes this row: the first value and the saltrouter wrap are asserted. |
| api | session | cnonce: python `randrange(0, 500000)` = `0..=499999`; saltrouter `randint(0, UINT_MAX)` = `0..=4294967295` | `client.py:151-153`; `sr_client.py:195`; pin: **none** (random; inject the RNG) | `auth.rs::nonce_upper`; `session.rs` | `-P unit: cnonce_range_api`; `-P unit: cnonce_range_saltrouter` | semantic | match | The `UINT_MAX` branch in `__generate_md5_nonce_hash` runs only when `_current_nonce is None` (`client.py:165`), which the normal flow never does. RE1 RT24 promotes this row: both ranges are asserted at their bounds. |
| api | session | session state: id `0` before login, `-1` after legacy logout; nonce empty before login; `XMO_INVALID_SESSION_ERR` resets id/nonce/request-id and raises | `client.py:96-98`, `:279-283`, `:583-585`; pin: `PT test_client_basic.py:1208`, `:1225`; saltrouter `SC:26` | `session.rs::Session` | `-P unit: session_invalid_reset`; `-P integration: session_relogin` | semantic | match | Saltrouter clears to a fresh `Session()` (`sr_client.py:179-180`), not `-1`; the mode must preserve each oracle's post-logout value. RE1 RT23 promotes this row: the reset and the re-login are both asserted. |
| api | retry | `Full`: 5 tries on connector/OS/server-disconnected; `ConnectorOnly`: 5 tries on connector only; `None`: 1 attempt | `client.py:232-251`; `sr_client.py:191-211`; pin: `PT test_request_retries.py:74`, `:87`; saltrouter single attempt `SC` | `retry.rs::RetryPolicy` | `-P unit: retry_policy_matrix`; `-P integration: retry_dropped_connection` | semantic | match | `backoff.expo` with default base/factor; a `ServerDisconnectedError` after a reboot must not be retried (`client.py:246-251`). RE1 RT25/RT26 promote this row: the attempt matrix and the after-send non-retry are asserted. |
| api | rest | REST `/api/v1`: `POST /login`, `POST /logout`, `GET /device`, `GET /home`, `GET /hosts`, `POST /device/reboot`; status 200/204 success; 401/403 unauthorized; 404 unsupported; 400 bad request | `client.py:383-411`, `:743-752`, `:805-825`, `:882-886`; pin: `PT test_client_basic.py:536`, `:693`, `:959`; no hardware | `client.rs::rest_request`; `client.rs::login`; `client.rs::logout` | `-P unit: rest_contract_endpoint_shapes`; `-P unit: rest_login_posts_form_and_absorbs_cookie`; `-P unit: rest_logout_posts_underscore_and_clears`; `-P unit: rest_login_401_is_authentication`; `-P unit: rest_status_errors_carry_body`; `-P unit: rest_204_is_empty`; `-P unit: rest_non_json_200_is_text` | semantic | unverified | `[BLOCKING]` §7.3: mocked only; the cookie name is firmware-defined and the path is the least hardware-tested (`ARCHITECTURE.md:444`). Owner decision 2026-12-06: implement the REST path mock-only; no REST hardware exists, so the row stays `unverified` and the blocker still prevents a `match` claim. RE2 RT32/RT34 assert the six shapes and the status map through the `Transport` seam. |
| api | session | REST cookie policy: accept a `Set-Cookie` on an IP literal only in REST mode; legacy rejects it; a supplied session is never replaced | `client.py:100-127`; pin: `PT test_client_basic.py:172`, `:191`, `:210` | `session.rs::CookieMap` | `-P unit: cookie_ip_literal_rest`; `-P unit: cookie_legacy_rejects`; `-P unit: cookie_absorb_and_header`; `-P unit: cookie_legacy_rejects_header`; `-P unit: cookie_reset_clears`; `-P unit: invalid_session_keeps_cookies`; `-P unit: rest_login_posts_form_and_absorbs_cookie`; `-P unit: legacy_ignores_set_cookie` | semantic | unverified | `reqwest`'s jar policy differs; the design uses an explicit name/value map (`DESIGN.md:282-295`). RE2 RT32/RT34 pin accept, replay, clear-on-logout and legacy rejection, but the cookie name is firmware-defined: the row stays `unverified` under the §7.3 mock-only blocker. |
| api | client | `ApiMode::AUTO`: legacy first; fall back to REST only on `UnsupportedHost` or `Unknown`/`BadRequest` whose text contains `service unavailable` or `<html`; restore legacy state if REST also fails | `client.py:544-573`, `:416-427`; pin: `PT test_client_basic.py:369`, `:410`, `:438`, `:465` | `client.rs::login`; `session.rs::ApiMode` | `-P unit: auto_legacy_success`; `-P unit: auto_fallback_on_unsupported_host`; `-P unit: auto_fallback_on_service_unavailable_text`; `-P unit: auto_fallback_on_html_text`; `-P unit: auto_no_fallback_on_authentication`; `-P unit: auto_rest_failure_restores_legacy_state`; `-P unit: auto_active_mode_is_observable` | semantic | unverified | A lockout (`LoginRetryErrorException`) must not fall back (`PT test_client_basic.py:504`). RE2 RT33 pins every branch, but the REST half is mock-only; the row stays `unverified` under the §7.3 mock-only blocker. |
| **Total** | **14 rows** | — | — | — | — | — | **11 match / 3 unverified** | The digest rows are promoted with vectors from `fixtures/auth-vectors.json` (`scripts/auth-vectors.py`, `hashlib`), not from a source test: the oracle's `PTC:154` and `PTC:190` mocks only use the methods without asserting their bytes. RE1 (RT23–RT26) promoted the session, retry and `logIn` divergence rows; RE2 (RT28–RT31) promotes MD5, MD5_NONCE and NONE. REST and `AUTO` stay `unverified` under the §7.3 mock-only amendment. |

### 3.3 Error → exception map

The oracle maps **description strings**, not numeric codes. Numeric codes appear in fixtures but
are not the discriminator (`source-inventory.md:40-48`). The map is split: request-level and
action-level in `ActionErrorHandler`, and `XMO_INVALID_SESSION_ERR` in `client.__send`.

**RE1 promoted all 13 rows.** RT20 maps the request-level descriptions and resets on
`XMO_INVALID_SESSION_ERR`; RT21 owns the action-level map and `ignore_unknown_paths`; RT22 owns the
legacy and REST status tables and the lossy decode; RT26 owns the re-login layer that makes the
invalid-session and auth triggers observable end-to-end.

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| api | errors | `XMO_AUTHENTICATION_ERR` → `AuthenticationException` | `action_error_exception_handler.py:74-75`; pin: `PT test_action_error_handler.py:111 test_from_error_description_maps_to_exception` | `errors.rs::ApiError::Authentication` | `-P unit: error_map_golden` | semantic | match | Variant identity; message text is not byte-matched. |
| api | errors | `XMO_ACCESS_RESTRICTION_ERR` → `AccessRestrictionException` | `action_error_exception_handler.py:77-78`; pin: `PT test_action_error_handler.py:111` | `errors.rs::ApiError::AccessRestriction` | `-P unit: error_map_golden` | semantic | match | Same golden map. |
| api | errors | `XMO_NON_WRITABLE_PARAMETER_ERR` → `NonWritableParameterException` | `action_error_exception_handler.py:80-81`; pin: `PT test_action_error_handler.py:111`; `PT test_client_basic.py:1236` | `errors.rs::ApiError::NonWritableParameter` | `-P unit: action_error_map_golden` | semantic | match | Action-level only. |
| api | errors | `XMO_INVALID_PATH_ERR` → `UnknownPathException` | `action_error_exception_handler.py:83-84`; `PATH_ERRORS` at `:26`; pin: `PT test_action_error_handler.py:111`; `PT test_client_basic.py:323` | `errors.rs::ApiError::UnknownPath` | `-P unit: action_error_map_golden`; `-P unit: invalid_path_suppressed_only_when_ignoring` | semantic | match | Suppressed only when `ignore_unknown_paths` is true (`:64-65`). |
| api | errors | `XMO_UNKNOWN_PATH_ERR` → `UnknownPathException` | `action_error_exception_handler.py:83-84`; pin: `PT test_action_error_handler.py:111`; `PT test_client_basic.py:997`, `:1015` | `errors.rs::ApiError::UnknownPath` | `-P unit: action_error_map_golden` | semantic | match | Same variant as `XMO_INVALID_PATH_ERR`; both are path errors (`:26`). |
| api | errors | `XMO_MAX_SESSION_COUNT_ERR` → `MaximumSessionCountException` | `action_error_exception_handler.py:86-87`; pin: `PT test_action_error_handler.py:111` | `errors.rs::ApiError::MaximumSessionCount` | `-P unit: error_map_golden` | semantic | match | Request-level; raises before actions (`:30-52`). |
| api | errors | `XMO_LOGIN_RETRY_ERR` → `LoginRetryErrorException` | `action_error_exception_handler.py:89-90`; pin: `PT test_action_error_handler.py:111`; `PT test_client_basic.py:1246` | `errors.rs::ApiError::LoginRetry` | `-P unit: error_map_golden` | semantic | match | Probe stops; it must not be treated as `Authentication` for fallback (`client.py:623-630`). |
| api | errors | any other description → `UnknownException` | `action_error_exception_handler.py:92`; pin: `PT test_action_error_handler.py:111` (`SOMETHING_UNEXPECTED`) | `errors.rs::ApiError::Unknown` | `-P unit: error_map_golden` | semantic | match | Catch-all. |
| api | errors | `XMO_INVALID_SESSION_ERR` → `InvalidSessionException`; resets id/nonce/request-id before raising | `client.py:279-283`; pin: `PT test_client_basic.py:1208`, `:1225` | `errors.rs::ApiError::InvalidSession` | `-P unit: invalid_session_reset`; `-P integration: invalid_session_relogin` | semantic | match | The auth retry layer then re-logs in once (`client.py:653-663`). |
| api | errors | transport status: 400 → `BadRequestException`, 404 → `UnsupportedHostException`, other non-200 → `UnknownException` | `client.py:254-266`; pin: **none for legacy status**; REST 400 `PT test_client_basic.py:126`, 401/403 `:149` | `errors.rs::from_legacy_status` | `-P unit: transport_status_map`; `-P unit: from_legacy_status_401_is_unknown` | semantic | match | REST and legacy are separate mappers; the legacy status map is source-only, so the 401-is-`Unknown` case is asserted explicitly. |
| api | errors | REST status: 401/403 → `UnauthorizedException`, 404 → `UnsupportedHostException`, 400 → `BadRequestException`, other → `UnknownException` | `client.py:383-402`; pin: `PT test_client_basic.py:126`, `:149` | `errors.rs::from_rest_status` | `-P unit: rest_status_map` | semantic | match | 204 returns `None`; non-JSON 200 returns text (`client.py:384-391`). |
| api | errors | `ignore_unknown_paths` suppresses `XMO_INVALID_PATH_ERR` and `XMO_UNKNOWN_PATH_ERR` only; other action errors still raise | `action_error_exception_handler.py:60-65`; pin: `PT test_client_basic.py:997`, `:1056`, `:1172` | `action.rs::check_reply`; `errors.rs` | `-P unit: ignore_unknown_paths_only` | semantic | match | A request-level auth error must not be masked by an action placeholder (`PT test_client_basic.py:1191`). |
| api | errors | `AuthenticationException <: UnauthorizedException`; preserve catch-equivalence with `is_unauthorized()` | `exceptions.py:30`; pin: **none** | `errors.rs::ApiError::is_unauthorized` | `-P unit: auth_is_unauthorized` | semantic | match | Rust has no inheritance; the helper covers both variants (`DESIGN.md:1033-1035`). |
| **Total** | **13 rows** | — | — | — | — | — | **13 match / 0 unverified** | The golden map test pins eight descriptions; the invalid-session, two status, suppression and hierarchy rows have their own named tests. |

### 3.4 Models

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| api | models | `Device` (37 optional fields); unknown keys dropped; `id = phys_address.upper()`, `name = user_host_name or host_name` | `models.py:11-69`; pin: **none**; `hosts` fixture defined at `PTC:62` but not asserted | `models.rs::Device` | `-P unit: device_parses_hosts_fixture`; `-P unit: model_assertions_match_hosts` | semantic | match | `[F]` `hosts.json`; do not add `deny_unknown_fields` (`models.py:54-59`). RE3 RT40 promotes the model and RT45 the assertion: the committed host list parses, `id`/`name` are derived, and every asserted field matches the values the oracle `Device(**decamelize(...))` constructor produces (`fixtures/model-assertions.json`). |
| api | models | `DeviceInfo` (37 fields; `mac_address` optional at the model, required on the legacy fallback path); unknown keys dropped | `models.py:74-127`; pin: `PT test_client_basic.py:1108`, `:1255`; `device_info` fixture defined at `PTC:56` but not asserted | `models.rs::DeviceInfo` | `-P unit: device_info_parses_fixture`; `-P unit: model_assertions_match_device_info` | semantic | match | `[F]` `device_info`, `device_info_fallback_partial`; the aggregate fixture is committed but unused by a source test. RE3 RT40 promotes the model and RT45 the assertion: the aggregate reply parses, the wire-typed `guiapi_version` and `locations` survive verbatim, and every asserted field matches the oracle `DeviceInfo(**decamelize(...))` values (`fixtures/model-assertions.json`). |
| api | models | `PortMapping` (19 fields, `uid` and `enable` required); `RemoteHost` is not a model field | `models.py:132-167`; pin: **none** | `models.rs::PortMapping` | `-P unit: port_mappings_synthetic_parses` | semantic | unverified | `[S]` synthesized; the CLI's `pm_row` reads `RemoteHost` from the raw dict (`cli.py:1137`), so the API and CLI surfaces differ here by design. RE3 RT41 parses the synthesized rows and RT45 anchors them in the suite, but a synthesized fixture is `oracle: false` and cannot flip `match`. |
| api | models | `SpeedTestResult` (6 required fields); timestamp int → explicit-offset string (`format_timestamp(epoch, offset)`); `block_traffic` parsed as an explicit boolean | `models.py:171-190`; pin: **none** | `models.rs::SpeedTestResult` | `-P unit: model_speedtest_block_traffic_false`; `-P unit: model_speedtest_synthetic` | semantic | fixed | `[S]` synthesized; `RD-1` fixes the `bool("false")` defect and `RD-3` the host-TZ-dependent timestamp. RE3 RT41/RT45: the two regression tests are in the `-P unit` gate, so the row is a complete deliberate divergence — `fixed`, not `match`, because the fixture is synthesized. |
| api | models | `WanStatus` (new): `status`, `ifname`, `last_change_secs`, `ipv4[]`, `ipv6[]`, `ipv6_prefixes[]`, `stats` | **NOT FOUND** in python-sagemcom-api; shape from `cli.py:892-916`; design `DESIGN.md:344-346`; pin: none | `models.rs::WanStatus` | `-P unit: model_wan_status_fixture` | semantic | unverified | `[F-live]` committed `wan_ip_data.json` (`kind: live-readonly`); no oracle model; the daemon step 3 depends on it. |
| **Total** | **5 rows** | — | — | — | — | — | **2 match / 1 fixed / 2 unverified** | `Device` and `DeviceInfo` are promoted against the committed oracle replies and the oracle-model assertion file. `PortMapping` has no oracle fixture or test; `WanStatus` has no oracle at all. `SpeedTestResult` is `fixed` with RD-1 and RD-3. |

---

## 4. Parity matrix — `saltrouter-cli` (the CLI)

Citation base: `cli.py`, `sr_client.py`, `output.py`, `config.py` at `2a1303c`. The target is
`crates/sagemcom-cli/src/commands.rs`; every leaf routes through the shared command module
(`DESIGN.md:809-837`). The command tree is **70 leaf commands + 10 groups** (counted from the
decorators at `cli.py:236-1710`; `source-inventory.md:107-111`). The 10 groups are `host`, `wifi`,
`dhcp`, `portfw`, `dmz`, `firewall`, `ddns`, `upnp`, `diag`, `system`; the 70 leaves are the
top-level commands plus the group leaves.

Only **9 of 70** leaves are exercised by the oracle's own tests (`source-inventory.md:146-149`):
`get`, `hosts`, `host rename`, `set`, `system reboot`, `describe`, `commands`, `paths`, `wifi show`.
The other **61** have no oracle test; they need synthesized cases and read-only or `--dry-run`
captures. The tier column is assigned per surface: `byte` for float-free compact JSON and exact
write acknowledgements; `semantic` for float-bearing output, arbitrary router JSON, shape summaries,
and text. A leaf marked `byte` still needs a fixture that proves all three conditions of §2.2; if a
float appears and condition (a) is unproven, the row is downgraded to `semantic` with a reason.

Raw-read policy: a CLI read leaf prints the oracle's raw wire object — the value the router
returned, with the wire's own camel-case keys — through the `get_many`/`read_wire_one` seam in
`commands.rs::Session`. The typed, decamelized API (`Device`, `DeviceInfo`, `WanStatus`,
`get_hosts`, `get_wan_status`) stays the library's contract for programmatic consumers; the CLI's
rows are the wire objects, with the `hosts` rows and the non-raw `wan` row the only two that derive
from a typed model before rendering.

A `rust_target` names the symbol that implements the row: a `run_*` handler in `commands.rs`, or the
`clap` subcommand enum in `cli.rs` for a group. Every write leaf's handler landed with RE8, so each
write cell names the implemented `run_*` symbol and each `rust_tests` cell names a test that is in
the gate (no planned names remain).

### 4.1 The 10 groups

A group has no behaviour of its own beyond registration and dispatch; the leaf rows carry the
contracts. The group row exists so no group is silently forgotten at cutover.

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | host | `host` group: 4 leaves (`show`, `rename`, `set-type`, `forget`); resolves an ID as uid, MAC, IP, friendly name, or host name, preferring active | `cli.py:617 host_grp`, `:601-614 resolve_host`; pin: `ST:88` (subset only) | `cli.rs::HostCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | `[T]` `ST:49` pins resolution for `host rename`; the group registration, the help listing and the `--help` exit are pinned by the three named tests. Only `host show` is read; the three write leaves are `match` via RE8 (2026-12-08). |
| cli | wifi | `wifi` group: 9 leaves (`list`, `show`, `set`, `radios`, `radio-set`, `clients`, `wps`, `scan`, `neighbors`) | `cli.py:709 wifi_grp`; pin: `ST:88` (subset only) | `cli.rs::WifiCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | `[T]` `ST:100` pins redaction on `wifi show`; registration and `--help` are pinned by the three named tests. The five read leaves and the four write leaves are all `match`. |
| cli | dhcp | `dhcp` group: 5 leaves (`leases`, `reservations`, `reserve`, `unreserve`, `set`) over pool alias `DEFAULT_POOL` | `cli.py:999 dhcp_grp`, `:959 POOL`; pin: `ST:88` (subset only) | `cli.rs::DhcpCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | Registration and `--help` are pinned by the three named tests; the pool alias is an oracle constant. `leases`/`reservations` are read; the three write leaves are `match` via RE8. |
| cli | portfw | `portfw` group: 5 leaves (`list`, `add`, `rm`, `enable`, `disable`) over `Device/NAT/PortMappings` | `cli.py:1143 portfw_grp`, `:1115 PM`; pin: `ST:88` (subset only) | `cli.rs::PortfwCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | `ST:88` asserts `portfw add` exists; registration and `--help` are pinned by the three named tests. Only `list` is read; the four write leaves are `match` via RE8. |
| cli | dmz | `dmz` group: 3 leaves (`show`, `set`, `off`) over `PortMapping[Service="DMZ"]` | `cli.py:1237 dmz_grp`, `:1234 DMZ`; pin: `ST:88` (subset only) | `cli.rs::DmzCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | Registration and `--help` are pinned by the three named tests. `show` is read; `set`/`off` are `match` via RE8. |
| cli | firewall | `firewall` group: 3 leaves (`show`, `level`, `ping`) | `cli.py:1278 firewall_grp`; pin: `ST:88` (subset only) | `cli.rs::FirewallCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | Registration and `--help` are pinned by the three named tests. `show` is read; `level`/`ping` are `match` via RE8. |
| cli | ddns | `ddns` group: 2 leaves (`show`, `set`) | `cli.py:1355 ddns_grp`; pin: `ST:88` (subset only) | `cli.rs::DdnsCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | Registration and `--help` are pinned by the three named tests. `show` is read; `set` is `match` via RE8. |
| cli | upnp | `upnp` group: 3 leaves (`show`, `on`, `off`) | `cli.py:1405 upnp_grp`; pin: `ST:88` (subset only) | `cli.rs::UpnpCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | Registration and `--help` are pinned by the three named tests. `show` is read; `on`/`off` are `match` via RE8. |
| cli | diag | `diag` group: 8 leaves (`ping`, `traceroute`, `nslookup`, `arping`, `dhcp-servers`, `arp`, `speedtest`, `speedtest-results`) | `cli.py:1504 diag_grp`; pin: `ST:88` (subset only) | `cli.rs::DiagCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | Registration and `--help` are pinned by the three named tests; the RPC names are enumerated at `cli.py:427-429`. `arp`/`speedtest-results` are read; the six write leaves are `match` via RE8. |
| cli | system | `system` group: 5 leaves (`reboot`, `factory-reset`, `password`, `logs`, `accounts`) | `cli.py:1614 system_grp`; pin: `ST:88` (subset only); `ST:61` pins `system reboot` | `cli.rs::SystemCommand` | `-P unit: test_clap_tree_registers_ten_oracle_groups_and_daemon`; `-P functional: test_cli_root_help_lists_eleven_groups`; `-P functional: test_cli_group_help_exits_zero` | semantic | match | `[T] [O]` registration and `--help` are pinned by the three named tests; `system reboot` live is operator-only. `logs`/`accounts` are read; the three destructive leaves are `match` via RE8, except `system reboot`, which stays `unverified` until the operator records the live transcript. |
| **Total** | **10 groups** | — | — | — | — | — | **10 match / 0 unverified** | Every group is registered in the `clap` tree and its `--help` exits zero. Groups are completeness rows; the read-leaf behaviour contracts are in §4.2/§4.3. |

### 4.2 Top-level leaf commands (23)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | root | `commands` → `[{cmd,args,opts,help}]` for every registered node | `cli.py:267 commands_cmd`; pin: `ST:88 test_commands_lists_everything` (subset) | `commands.rs::run_commands` | `-P functional: test_cli_commands_lists_every_group` | semantic | match | `[T]` subset; Click's tree is not cloned, so the shape is a semantic port (`DESIGN.md:906-907`). The test asserts every group, the five raw reads, and non-empty args/opts/help for every row. The contract is limited to the nodes this `clap` tree registers; Click-node parity beyond that is not claimed. |
| cli | root | `paths TERMS...` → named exclusion: the GUI XPath catalog is not bundled, so every invocation returns the typed `UnknownPath("catalog unavailable")` router error and exits 4; no catalog search is ported | `cli.py:300 paths_cmd`, `:296 _catalog`; pin: `ST:94 test_paths_catalog_search` (search not ported) | `commands.rs::run_paths` | `-P functional: test_cli_paths_catalog_unavailable_exit_four` | byte | fixed | `[T]`; RT05 decision 2026-12-07: `gui_xpaths.json` (368,674 bytes / 3,419 entries, `source-inventory.md:98-100`) is **not bundled**, so this is a deliberate divergence, `RD-9` (§7.1), and a named exclusion in §7.2. The command exists and returns the typed `UnknownPath("catalog unavailable")` router error (exit 4); the tier is `byte` because the whole contract is the exact exit code. No catalog search is claimed. |
| cli | raw | `get XPATH...` → one value, or `{xpath: value}` for several; multi-match predicate returns a list | `cli.py:319 get_cmd`; pin: `ST:32 test_get_scalar`, `ST:70 test_router_error_exit_code` | `cli.rs::run_get` | `-P functional: test_cli_get_single_xpath`; `-P functional: test_cli_get_multi_xpaths`; `-P functional: test_cli_get_predicate_returns_a_list`; `-P functional: test_cli_get_single_router_error_exits_four` | semantic | match | `[T] [C]`; arbitrary router JSON can contain floats; the scalar `UpTime` case is byte-checkable. The committed `cli_get_*.json` fixtures are synthesized (`oracle: false`). |
| cli | raw | `tree XPATH -d N` → shape-only summary (`{N keys}`, `[N items]`, first item) | `cli.py:335 tree_cmd`, `output.py:145-161 summarize`; pin: none | `commands.rs::run_tree` | `-P functional: test_cli_tree_default_depth`; `-P functional: test_cli_tree_deeper_depth_expands_one_more_level`; `-P functional: test_cli_tree_never_dumps_values_below_the_cut`; `-P functional: test_cli_tree_router_error_exits_four` | semantic | match | `[C]`; the defaults are transcribed from the pin — `xpath=Device`, `depth=1` (`cli.py:335-342`); the summary strings are Python-specific (`output.py:149-160`). Fixture `cli_tree.json` is synthesized (`oracle: false`). |
| cli | raw | `describe XPATH...` → value/type/writable/kind/enum/min/max/pattern/default | `cli.py:344 describe_cmd`; pin: `ST:82 test_describe` | `commands.rs::run_describe` | `-P functional: test_cli_describe_single`; `-P functional: test_cli_describe_container_is_node_and_multi_is_a_list` | semantic | match | `[T] [C]`; the field list is transcribed from the pin (`xpath`, `value`, `type`, `writable`, `kind`, `enum`, `min-value`/`max-value`, `min-length`/`max-length`, `pattern`, `default`; `cli.py:344-374`); capability values may include floats. `cli_describe*.json` are synthesized (`oracle: false`). |
| cli | raw | `set XPATH VALUE -t auto/str/int/bool/json [--dry-run]` → action or ack; `parse_value` semantics | `cli.py:376 set_cmd`, `:170-188 parse_value`; pin: `ST:55 test_dry_run_sends_nothing` | `commands.rs::run_set` | `-P functional: test_cli_set_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_set_auto_emits_a_json_literal`; `-P functional: test_cli_set_str_emits_a_string_set_value`; `-P functional: test_cli_set_bool_emits_a_boolean_set_value`; `-P functional: test_cli_set_int_emits_a_number_set_value`; `-P functional: test_cli_set_json_emits_an_object_set_value` | semantic | match | `[T] [D]` `cli_set_dry_run.json` compared as parsed JSON; dry-run sends nothing (`ST:55`); RE8 RT80 asserts each `-t` type parses to the oracle value and `test_cli_set_invalid_bool_exits_two_and_sends_nothing` pins the usage error. Float repr stays unproven (RT04 corpus), so the tier stays `semantic`. |
| cli | raw | `add XPATH VALUE_JSON [--uid] [--dry-run]` → `addChild` action or ack | `cli.py:395 add_cmd`; pin: none | `commands.rs::run_add` | `-P functional: test_cli_add_emits_an_add_child_action`; `-P functional: test_cli_add_with_uid_adds_the_uid_parameter`; `-P functional: test_cli_add_invalid_json_exits_two_and_sends_nothing` | semantic | match | `[D]` action shape (`cli_add_dry_run.json`, synthesized, `oracle: false`); no oracle test. RE8 RT81 asserts the action, the optional `uid`, the dry-run shape and the exit-2 zero-send path. Float repr unproven (RT04 corpus), so the tier stays `semantic`. |
| cli | raw | `delete XPATH [--dry-run] [--yes]` → `deleteChild`; without `--yes` exits 6 | `cli.py:406 delete_cmd`; pin: none | `commands.rs::run_delete` | `-P functional: test_cli_delete_dry_run_sends_nothing`; `-P functional: test_cli_delete_with_yes_sends_exactly_one_action`; `-P functional: test_cli_delete_without_yes_exits_six_and_sends_nothing` | semantic | match | `[D]` `cli_delete_dry_run.json` (synthesized, `oracle: false`); confirmation path `cli.py:134-140`. RE8 RT81 asserts the dry-run shape, the single send with `--yes` and the exit-6 zero-send refusal. |
| cli | raw | `rpc XPATH METHOD [KEY=VAL... or --json] [--dry-run] [--yes]` → RPC action or ack; `reboot`/`reinitialize` need `--yes` | `cli.py:416 rpc_cmd`; pin: none (client-level `SC:62` pins `reboot` source) | `commands.rs::run_rpc` | `-P functional: test_cli_rpc_json_parameters`; `-P functional: test_cli_rpc_key_value_parameters`; `-P functional: test_cli_rpc_reboot_dry_run_sends_nothing`; `-P functional: test_cli_rpc_reboot_without_yes_exits_six_and_sends_nothing`; `-P functional: test_cli_rpc_reinitialize_without_yes_exits_six_and_sends_nothing` | semantic | match | `[D] [O]` `cli_rpc_reboot_dry_run.json` (synthesized, `oracle: false`); RE8 RT82 asserts both parameter forms, the `{"source":"GUI"}` override in the dry-run fixture (`cli.py:435`, `sr_client.py:328-331`) and the `--yes` gate for `reboot`/`reinitialize`. Operator-only; no agent executes the live command; the live proof waits until all epics are complete and the operator is onsite. Float repr unproven (RT04 corpus), so the tier stays `semantic`. |
| cli | raw | `batch FILE [--dry-run] [--yes]` → per-action results; destructive actions need `--yes` | `cli.py:442 batch_cmd`; pin: none | `commands.rs::run_batch` | `-P functional: test_cli_batch_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_batch_reports_per_action_outcomes`; `-P functional: test_cli_batch_mixed_with_yes_sends_one_batch`; `-P functional: test_cli_batch_destructive_without_yes_exits_six_and_sends_nothing`; `-P functional: test_cli_batch_missing_file_exits_two_and_sends_nothing`; `-P functional: test_cli_batch_non_array_exits_two_and_sends_nothing` | semantic | match | `[D]` `cli_batch_dry_run.json` (synthesized, `oracle: false`); arbitrary action JSON and results; RE8 RT82 proves per-action outcomes, the destructive gate (`cli.py:459-460`) and the two exit-2 input errors. |
| cli | session | `login` → `{ok,host,user,session_id}` and caches the session | `cli.py:468 login_cmd`; pin: none (client `SC:8`) | `cli.rs::run_login` | `-P functional: test_login_output_bytes`; `-P functional: test_login_failed_exits_three_and_writes_no_cache` | byte | match | `[F]` a committed fake-modem functional fixture proves the byte surface; the live session id is cutover-only; output has no floats. RE6 RT66 runs both against the fake modem: the exact JSON plus newline is byte-compared, and a failed login exits 3 and writes no cache. |
| cli | session | `logout` → `{ok:true}` and clears the cache | `cli.py:477 logout_cmd`; `sr_client.py:237-243 logout`; pin: none | `cli.rs::run_logout` | `-P functional: test_logout_clears_cache` | byte | match | `[F]` a committed fake-modem functional fixture proves the byte surface; the live session id is cutover-only. The legacy logout action has no source test. RE6 RT66 pins the output and the cache clear against the fake modem; RE7 Phase 0 aligns the failure path with saltrouter's client at the pin — a failed `logOut` is swallowed, the cache is cleared, and `{"ok":true}` exits 0 (`vendor/saltrouter-cli/src/saltrouter_cli/client.py:237-243`). |
| cli | overview | `status` → device, uptime, WAN, fiber, Wi-Fi, clients, CPU/memory summary | `cli.py:515 status_cmd`; pin: none | `commands.rs::run_status` | `-P functional: test_cli_status` | semantic | match | `[C]`; contains `mem_used_pct = round(..., 1)` (`cli.py:541`) and temperature, so float condition (a) applies. `cli_status.json` is synthesized (`oracle: false`). |
| cli | overview | `info [--processes]` → scalars plus MemoryStatus/CPU/Temperatures/Processes | `cli.py:570 info_cmd`; pin: none | `commands.rs::run_info` | `-P functional: test_cli_info`; `-P functional: test_cli_info_processes` | semantic | match | `[C]`; CPU/temperature values may be floats. `cli_info.json` is synthesized (`oracle: false`). |
| cli | hosts | `hosts [-a] [--raw]` → compact rows or raw host objects; active only by default | `cli.py:591 hosts_cmd`; pin: `ST:37 test_hosts_active_only_and_fields`, `ST:43 test_where_and_tsv` | `commands.rs::run_hosts` | `-P functional: test_cli_hosts`; `-P functional: test_cli_hosts_all_includes_inactive`; `-P functional: test_cli_hosts_raw_returns_full_objects`; `-P functional: test_cli_hosts_missing_name_renders` | semantic | match | `[T] [C]`; row fields `uid/name/ip/mac/link/type/lease_s` (`cli.py:499-512`); `cli_hosts.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | wan | `wan [--raw]` → `{status,ifname,last_change_secs,ipv4[],ipv6[],ipv6_prefixes[],stats{}}` from `IP_DATA` | `cli.py:880 wan_cmd`; pin: none | `commands.rs::run_wan`; `models.rs::WanStatus` | `-P functional: test_cli_wan`; `-P functional: test_cli_wan_raw` | semantic | match | `[C]` live `IP_DATA` capture (`wan_ip_data.json`, `kind: live-readonly`); no floats in the projected shape (`cli.py:892-916`); this is the secondary oracle for `get_wan_status`. The tier is `semantic`: the fixture is a live-readonly shape capture, not an oracle source output. |
| cli | wan | `fiber` → optical module status, rx/tx dBm, temperature, voltage, bias, alarms | `cli.py:920 fiber_cmd`; pin: none | `commands.rs::run_fiber` | `-P functional: test_cli_fiber` | semantic | match | `[C]`; `_milli` produces floats (`cli.py:931-935`), condition (a). `cli_fiber.json` is synthesized (`oracle: false`). |
| cli | wan | `lan` → LAN IPv4, DHCP server state, pool settings | `cli.py:974 lan_cmd`; pin: none | `commands.rs::run_lan` | `-P functional: test_cli_lan` | semantic | match | `[C]`; no floats in the projected shape. `cli_lan.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | services | `dns` → hostnames, local domains, servers, relay | `cli.py:1337 dns_cmd`; pin: none | `commands.rs::run_dns` | `-P functional: test_cli_dns` | semantic | match | `[C]`; no floats. `cli_dns.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | services | `time` → scalar `Device/Time` fields | `cli.py:1443 time_cmd`; pin: none | `commands.rs::run_time` | `-P functional: test_cli_time` | semantic | match | `[C]`; arbitrary scalars may include floats. `cli_time.json` is synthesized (`oracle: false`). |
| cli | services | `voice` → `{lines[],ports[]}` from `Device/Services/VoiceServices` | `cli.py:1450 voice_cmd`; pin: none | `commands.rs::run_voice` | `-P functional: test_cli_voice` | semantic | match | `[C]`; projected strings/ints only. `cli_voice.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | services | `usb` → `Device/USB` | `cli.py:1469 usb_cmd`; pin: none | `commands.rs::run_usb` | `-P functional: test_cli_usb` | semantic | match | `[C]`; arbitrary nested JSON. `cli_usb.json` is synthesized (`oracle: false`). |
| cli | services | `leds [on/off]` → read `{power_saving,mode}` or set `LedPowerSaving` | `cli.py:1476 leds_cmd`; pin: none | `commands.rs::run_leds` | `-P functional: test_cli_leds_read_sends_no_write`; `-P functional: test_cli_leds_on_sends_one_set_value`; `-P functional: test_cli_leds_on_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_leds_off_dry_run_matches_the_fixture_and_sends_nothing` | semantic | match | `[C] [D]` the read sends no write; RE8 RT87 asserts the write half (`set_action(..., mode == "off")`, `cli.py:1493`) and that both dry-runs send nothing. `cli_leds.json`, `cli_leds_on_dry_run.json` and `cli_leds_off_dry_run.json` are synthesized (`oracle: false`), so the tier is `semantic`: they prove the row's shape, not the oracle's bytes. |
| **Total** | **23 leaves** | — | — | — | — | — | **22 match / 1 fixed / 0 unverified** | 15 of the 16 read leaves and both session commands (`login`, `logout`) are `match`; `paths` is `fixed` under `RD-9`; the five write leaves (`set`, `add`, `delete`, `rpc`, `batch`) are `match` via RE8 (2026-12-08); `rpc`'s live half stays operator-only. The fixture-backed read rows are synthesized (`oracle: false`) except the live-readonly `wan_ip_data.json`; `commands` and `paths` use no fixture. |

### 4.3 Group leaf commands (47)

#### `host` leaves (4)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | host | `host show IDENT` → full host object | `cli.py:622 host_show`; pin: none | `commands.rs::run_host_show` | `-P functional: test_cli_host_show`; `-P functional: test_cli_host_show_miss_exits_seven` | semantic | match | `[C]`; ID resolution `cli.py:601-614`; `ST:49` pins resolution only for `rename`; float repr unproven (RT04 corpus). `cli_host_show.json` is synthesized (`oracle: false`). |
| cli | host | `host rename IDENT NAME [--dry-run]` → set `UserFriendlyName` or ack | `cli.py:630 host_rename`; pin: `ST:49 test_host_resolution_prefers_active` | `commands.rs::run_host_rename` | `-P functional: test_cli_host_rename_dry_run_matches_the_fixture_and_sends_no_write`; `-P functional: test_cli_host_rename_sets_the_friendly_name` | semantic | match | `[T] [D]` `cli_host_rename_dry_run.json`; RE8 RT83 asserts the `UserFriendlyName` set and the dry-run fixture (which contains `@uid="2"`, `ST:49-52`) sends no write. |
| cli | host | `host set-type IDENT TYPE [--dry-run]` → set `UserDeviceType` or ack | `cli.py:641 host_set_type`; pin: none | `commands.rs::run_host_set_type` | `-P functional: test_cli_host_set_type_sets_the_device_type` | semantic | match | `[D]` `cli_host_set_type_dry_run.json` (synthesized, `oracle: false`); no oracle test. RE8 RT83 asserts the `UserDeviceType` set, its dry-run shape and zero write actions. |
| cli | host | `host forget IDENT [--dry-run] [--yes]` → `deleteChild`; without `--yes` exits 6 | `cli.py:652 host_forget`; pin: none | `commands.rs::run_host_forget` | `-P functional: test_cli_host_forget_deletes_the_host`; `-P functional: test_cli_host_forget_dry_run_previews_the_delete_and_sends_no_write`; `-P functional: test_cli_host_forget_without_yes_exits_six_and_sends_no_delete` | semantic | match | `[D]` `cli_host_forget_dry_run.json` (synthesized, `oracle: false`); RE8 RT83 asserts the `deleteChild`, the dry-run preview and the exit-6 zero-send refusal (`cli.py:134-140`). |
| **Total** | **4 leaves** | — | — | — | — | — | **4 match / 0 unverified** | All four leaves are `match`: `host show` is the read leaf and the three writes landed with RE8. |

#### `wifi` leaves (9)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | wifi | `wifi list` → rows joining SSID, AP, radio, security, channel, clients | `cli.py:714 wifi_list`, `:666-699 _wifi_rows`; pin: none | `commands.rs::run_wifi_list` | `-P functional: test_cli_wifi_list` | semantic | match | `[C]`; no floats in the projected row; redaction applies to `password`. `cli_wifi_list.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | wifi | `wifi show IDENT` → one network row | `cli.py:721 wifi_show`; pin: `ST:100 test_secrets_redacted` | `commands.rs::run_wifi_show` | `-P functional: test_cli_wifi_show` | semantic | match | `[T] [C]`; test asserts `password` → `"***"` and `--show-secrets` bypass (`ST:100-115`); `cli_wifi_show.json` is synthesized (`oracle: false`), so the tier is `semantic`: the oracle test pins redaction, not the row's bytes. |
| cli | wifi | `wifi set IDENT [--ssid/--password/--security/--enable/--hidden/--isolation/--wps] [--dry-run]` | `cli.py:729 wifi_set`; pin: none | `commands.rs::run_wifi_set` | `-P functional: test_cli_wifi_set_dry_run_matches_the_fixture_and_sends_no_write`; `-P functional: test_cli_wifi_set_sends_only_the_supplied_parameters`; `-P functional: test_cli_wifi_set_password_sets_the_key_passphrase`; `-P functional: test_cli_wifi_set_without_options_exits_two` | semantic | match | `[D]` `cli_wifi_set_dry_run.json` (synthesized, `oracle: false`); RE8 RT84 asserts a partial `set` sends only the supplied parameters, that its dry-run shape sends no write, and that no options is a usage error (`cli.py:760-761`). |
| cli | wifi | `wifi radios` → radio settings rows | `cli.py:765 wifi_radios`; pin: none | `commands.rs::run_wifi_radios` | `-P functional: test_cli_wifi_radios` | semantic | match | `[C]`; projected fields are strings/ints (`cli.py:769-785`). `cli_wifi_radios.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | wifi | `wifi radio-set RADIO [--channel/--bandwidth/--enable/--power] [--dry-run]` | `cli.py:788 wifi_radio_set`; pin: none | `commands.rs::run_wifi_radio_set` | `-P functional: test_cli_wifi_radio_set_dry_run_matches_the_fixture_and_sends_no_write`; `-P functional: test_cli_wifi_radio_set_auto_channel_sets_the_auto_flag`; `-P functional: test_cli_wifi_radio_set_invalid_channel_exits_two`; `-P functional: test_cli_wifi_radio_set_without_options_exits_two` | semantic | match | `[D]` `cli_wifi_radio_set_dry_run.json` (synthesized, `oracle: false`); `auto` sets `AutoChannelEnable=true`, otherwise false plus `Channel` (`cli.py:800-804`). RE8 RT84 asserts the action, its dry-run shape, the auto flag and the two usage errors. |
| cli | wifi | `wifi clients [-a]` → client rows with name/mac/ip/ap/ssid/signal/rates | `cli.py:816 wifi_clients`; pin: none | `commands.rs::run_wifi_clients` | `-P functional: test_cli_wifi_clients`; `-P functional: test_cli_wifi_clients_all_includes_inactive` | semantic | match | `[C]`; projected ints/strings (`cli.py:834-847`). `cli_wifi_clients.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | wifi | `wifi wps IDENT [--dry-run]` → `startWPS` action or ack | `cli.py:851 wifi_wps`; pin: none | `commands.rs::run_wifi_wps` | `-P functional: test_cli_wifi_wps_starts_wps_on_the_access_point` | semantic | match | `[D]` `cli_wifi_wps_dry_run.json` (synthesized, `oracle: false`); no oracle test. RE8 RT84 asserts the `startWPS` action and its dry-run shape. |
| cli | wifi | `wifi scan [RADIO] [--dry-run]` → `scanWifi` action or ack | `cli.py:861 wifi_scan`; pin: none | `commands.rs::run_wifi_scan` | `-P functional: test_cli_wifi_scan_defaults_to_radio2g4`; `-P functional: test_cli_wifi_scan_dry_run_matches_the_fixture_and_sends_no_write`; `-P functional: test_cli_wifi_scan_returns_the_scan_action` | semantic | match | `[D]` `cli_wifi_scan_dry_run.json` (synthesized, `oracle: false`); default radio `RADIO2G4` (`cli.py:862`). RE8 RT84 asserts the action, its dry-run shape, never a fabricated result. |
| cli | wifi | `wifi neighbors` → last neighbor scan payload | `cli.py:870 wifi_neighbors`; pin: none | `commands.rs::run_wifi_neighbors` | `-P functional: test_cli_wifi_neighbors` | semantic | match | `[C]`; arbitrary nested diagnostic payload. `cli_wifi_neighbors.json` is synthesized (`oracle: false`). |
| **Total** | **9 leaves** | — | — | — | — | — | **9 match / 0 unverified** | The five read leaves and the four write leaves are all `match`. |

#### `dhcp` leaves (5)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | dhcp | `dhcp leases [-a]` → rows name/ip/mac/lease_s/active | `cli.py:1004 dhcp_leases`; pin: none | `commands.rs::run_dhcp_leases` | `-P functional: test_cli_dhcp_leases`; `-P functional: test_cli_dhcp_leases_all_includes_inactive` | semantic | match | `[C]`; joins pool clients with hosts (`cli.py:1009-1027`). `cli_dhcp_leases.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | dhcp | `dhcp reservations` → rows alias/mac/ip/enabled | `cli.py:1034 dhcp_reservations`; pin: none | `commands.rs::run_dhcp_reservations` | `-P functional: test_cli_dhcp_reservations` | semantic | match | `[C]`; reads `DEFAULT_POOL/StaticAddresses` (`cli.py:959,1031`). `cli_dhcp_reservations.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | dhcp | `dhcp reserve MAC IP [--dry-run]` → `addChild` or ack; non-MAC resolves a host | `cli.py:1046 dhcp_reserve`; pin: none | `commands.rs::run_dhcp_reserve` | `-P functional: test_cli_dhcp_reserve_adds_a_static_address`; `-P functional: test_cli_dhcp_reserve_resolves_a_non_mac_identifier` | semantic | match | `[D]` `cli_dhcp_reserve_dry_run.json` (synthesized, `oracle: false`); MAC normalisation `cli.py:1053-1060`. RE8 RT85 asserts the `addChild`, its dry-run shape and the host resolution for a non-MAC identifier. |
| cli | dhcp | `dhcp unreserve IDENT [--dry-run] [--yes]` → `deleteChild`; exit 6 without `--yes` | `cli.py:1066 dhcp_unreserve`; pin: none | `commands.rs::run_dhcp_unreserve` | `-P functional: test_cli_dhcp_unreserve_deletes_the_reservation`; `-P functional: test_cli_dhcp_unreserve_miss_exits_seven`; `-P functional: test_cli_dhcp_unreserve_without_yes_exits_six_and_sends_no_delete` | semantic | match | `[D]` `cli_dhcp_unreserve_dry_run.json` (synthesized, `oracle: false`); searches alias/IP/MAC (`cli.py:1073-1082`). RE8 RT85 asserts the `deleteChild`, the dry-run preview, the exit-7 miss and the exit-6 zero-send refusal. |
| cli | dhcp | `dhcp set [--enable/--start/--end/--lease-time/--dns/--domain] [--dry-run]` | `cli.py:1085 dhcp_set`; pin: none | `commands.rs::run_dhcp_set` | `-P functional: test_cli_dhcp_set_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_dhcp_set_sends_the_pool_changes`; `-P functional: test_cli_dhcp_set_without_options_exits_two` | semantic | match | `[D]` `cli_dhcp_set_dry_run.json` (synthesized, `oracle: false`); RE8 RT85 asserts the pool changes, the dry-run shape and the usage error when no option is given (`cli.py:1108-1109`). |
| **Total** | **5 leaves** | — | — | — | — | — | **5 match / 0 unverified** | `leases` and `reservations` are read; the three write leaves landed with RE8. |

#### `portfw` leaves (5)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | portfw | `portfw list [-a]` → rows uid/alias/desc/enabled/status/proto/ext_port/int_port/ip/remote/service/creator | `cli.py:1148 portfw_list`, `:1123-1140 pm_row`; pin: none | `commands.rs::run_portfw_list` | `-P functional: test_cli_portfw_list`; `-P functional: test_cli_portfw_list_all_keeps_every_mapping` | semantic | match | `[C]`; without `-a`, filters `Service="DMZ"` and creators `UPNP`/`HIDDEN` (`cli.py:1153-1157`). `cli_portfw_list.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | portfw | `portfw add --ip --ext-port [--int-port/--proto/--desc/--remote-host/--disabled] [--dry-run]` | `cli.py:1166 portfw_add`; pin: none | `commands.rs::run_portfw_add` | `-P functional: test_cli_portfw_add_creates_the_rule`; `-P functional: test_cli_portfw_add_dry_run_matches_the_fixture_and_sends_no_write`; `-P functional: test_cli_portfw_add_resolves_a_non_ip_identifier`; `-P functional: test_cli_portfw_add_invalid_ext_port_exits_two` | semantic | match | `[D]` `cli_portfw_add_dry_run.json` (synthesized, `oracle: false`); alias `PORTFW_RULE_<max+1>` (`cli.py:1183-1196`). RE8 RT85 asserts the rule, its dry-run shape, the host resolution and the exit-2 port validation. |
| cli | portfw | `portfw rm UID... [--dry-run] [--yes]` → `deleteChild`; exit 6 without `--yes` | `cli.py:1206 portfw_rm`; pin: none | `commands.rs::run_portfw_rm` | `-P functional: test_cli_portfw_rm_deletes_the_rules`; `-P functional: test_cli_portfw_rm_without_yes_exits_six_and_sends_nothing` | semantic | match | `[D]` `cli_portfw_rm_dry_run.json` (synthesized, `oracle: false`); `_pm_xpath` at `cli.py:1202-1203`. RE8 RT85 asserts the multi-UID delete, its dry-run shape and the exit-6 zero-send refusal. |
| cli | portfw | `portfw enable UID... [--dry-run]` → set `Enable=true` | `cli.py:1216 portfw_enable`; pin: none | `commands.rs::run_portfw_enable` | `-P functional: test_cli_portfw_enable_sets_the_enable_flag` | semantic | match | `[D]` `cli_portfw_enable_dry_run.json` (synthesized, `oracle: false`); no oracle test. RE8 RT85 asserts the `Enable=true` set and its dry-run shape. |
| cli | portfw | `portfw disable UID... [--dry-run]` → set `Enable=false` | `cli.py:1225 portfw_disable`; pin: none | `commands.rs::run_portfw_disable` | `-P functional: test_cli_portfw_disable_clears_the_enable_flag` | semantic | match | `[D]` `cli_portfw_disable_dry_run.json` (synthesized, `oracle: false`); no oracle test. RE8 RT85 asserts the `Enable=false` set and its dry-run shape. |
| **Total** | **5 leaves** | — | — | — | — | — | **5 match / 0 unverified** | `list` is read; the four write leaves landed with RE8. |

#### `dmz` leaves (3)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | dmz | `dmz show` → `{enabled,status,ip,mac}` | `cli.py:1242 dmz_show`; pin: none | `commands.rs::run_dmz_show` | `-P functional: test_cli_dmz_show` | semantic | match | `[C]`; reads `PortMapping[Service="DMZ"]` (`cli.py:1234,1246`). `cli_dmz_show.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | dmz | `dmz set TARGET [--dry-run]` → set `InternalClient` and `Enable=true` | `cli.py:1257 dmz_set`; pin: none | `commands.rs::run_dmz_set` | `-P functional: test_cli_dmz_set_enables_the_dmz`; `-P functional: test_cli_dmz_set_resolves_a_host_identifier` | semantic | match | `[D]` `cli_dmz_set_dry_run.json` (synthesized, `oracle: false`); non-IP target resolves a host (`cli.py:1263`). RE8 RT86 asserts both `setValue`s, their dry-run shape and the host resolution. |
| cli | dmz | `dmz off [--dry-run]` → set `Enable=false` | `cli.py:1267 dmz_off`; pin: none | `commands.rs::run_dmz_off` | `-P functional: test_cli_dmz_off_disables_the_dmz` | semantic | match | `[D]` `cli_dmz_off_dry_run.json` (synthesized, `oracle: false`); no oracle test. RE8 RT86 asserts the `Enable=false` set and its dry-run shape. |
| **Total** | **3 leaves** | — | — | — | — | — | **3 match / 0 unverified** | `show` is read; `set`/`off` landed with RE8. |

#### `firewall` leaves (3)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | firewall | `firewall show` → level, config, advanced level, type, detection, levels, interfaces | `cli.py:1283 firewall_show`; pin: none | `commands.rs::run_firewall_show` | `-P functional: test_cli_firewall_show` | semantic | match | `[C]`; projected strings/bools (`cli.py:1288-1304`). `cli_firewall_show.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | firewall | `firewall level LEVEL [--dry-run]` → set `Device/Firewall/Config`; `Advanced` canonicalised | `cli.py:1307 firewall_level`; pin: none | `commands.rs::run_firewall_level` | `-P functional: test_cli_firewall_level_canonicalises_advanced` | semantic | match | `[D]` `cli_firewall_level_dry_run.json` (synthesized, `oracle: false`); `{"advanced": "Advanced"}` (`cli.py:1315`). RE8 RT86 asserts the canonicalisation and its dry-run shape. |
| cli | firewall | `firewall ping on/off [--iface] [--v6] [--dry-run]` → set `RespondToPing4/6`; unknown iface exits 7 | `cli.py:1319 firewall_ping`; pin: none | `commands.rs::run_firewall_ping` | `-P functional: test_cli_firewall_ping_dry_run_matches_the_fixture_and_sends_no_write`; `-P functional: test_cli_firewall_ping_sets_the_interface_flag`; `-P functional: test_cli_firewall_ping_v6_sets_respond_to_ping6`; `-P functional: test_cli_firewall_ping_unknown_interface_exits_seven` | semantic | match | `[D]` `cli_firewall_ping_dry_run.json` (synthesized, `oracle: false`); interface lookup and `not_found` (`cli.py:1327-1334`). RE8 RT86 asserts the v4/v6 flags, the dry-run shape and the exit-7 unknown interface. |
| **Total** | **3 leaves** | — | — | — | — | — | **3 match / 0 unverified** | `show` is read; `level`/`ping` landed with RE8. |

#### `ddns` leaves (2)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | ddns | `ddns show` → `{clients[],services[]}` | `cli.py:1360 ddns_show`; pin: none | `commands.rs::run_ddns_show` | `-P functional: test_cli_ddns_show` | semantic | match | `[C]`; `scalars(c)` may include floats (`cli.py:1368`). `cli_ddns_show.json` is synthesized (`oracle: false`). |
| cli | ddns | `ddns set [--enable/--service/--username/--password/--hostname] [--dry-run]` | `cli.py:1376 ddns_set`; pin: none | `commands.rs::run_ddns_set` | `-P functional: test_cli_ddns_set_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_ddns_set_sends_the_client_changes`; `-P functional: test_cli_ddns_set_without_options_exits_two` | semantic | match | `[D]` `cli_ddns_set_dry_run.json` (synthesized, `oracle: false`); RE8 RT86 asserts the client changes, the dry-run shape and the usage error when no option is given (`cli.py:1400-1401`). |
| **Total** | **2 leaves** | — | — | — | — | — | **2 match / 0 unverified** | `show` is read; `set` landed with RE8. |

#### `upnp` leaves (3)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | upnp | `upnp show` → `{enabled,igd,mappings[]}` | `cli.py:1410 upnp_show`; pin: none | `commands.rs::run_upnp_show` | `-P functional: test_cli_upnp_show` | semantic | match | `[C]`; mappings use `pm_row` and filter `Creator="UPNP"` (`cli.py:1414-1421`). `cli_upnp_show.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| cli | upnp | `upnp on [--dry-run]` → set `Enable` and `UPnPIGD` true | `cli.py:1425 upnp_on`; pin: none | `commands.rs::run_upnp_on` | `-P functional: test_cli_upnp_on_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_upnp_on_enables_upnp` | semantic | match | `[D]` `cli_upnp_on_dry_run.json` (synthesized, `oracle: false`); two actions (`cli.py:1430`). RE8 RT86 asserts both actions and the dry-run shape. |
| cli | upnp | `upnp off [--dry-run]` → set `UPnPIGD` and `Enable` false | `cli.py:1433 upnp_off`; pin: none | `commands.rs::run_upnp_off` | `-P functional: test_cli_upnp_off_disables_upnp` | semantic | match | `[D]` `cli_upnp_off_dry_run.json` (synthesized, `oracle: false`); action order is `UPnPIGD` then `Enable` (`cli.py:1438-1439`). RE8 RT86 asserts the order and the dry-run shape. |
| **Total** | **3 leaves** | — | — | — | — | — | **3 match / 0 unverified** | `show` is read; `on`/`off` landed with RE8. |

#### `diag` leaves (8)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | diag | `diag ping HOST [-c] [--iface] [--dry-run]` → `ping` RPC or ack | `cli.py:1509 diag_ping`; pin: none | `commands.rs::run_diag_ping` | `-P functional: test_cli_diag_ping_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_diag_ping_sends_the_ping_rpc` | semantic | match | `[D]` `cli_diag_ping_dry_run.json` (synthesized, `oracle: false`); `_iface_ref` does a live get unless dry-run (`cli.py:1526`), so the dry-run test also proves zero requests. RE8 RT86. |
| cli | diag | `diag traceroute HOST [-c] [--iface] [--dry-run]` → `traceRoute` RPC or ack | `cli.py:1534 diag_traceroute`; pin: none | `commands.rs::run_diag_traceroute` | `-P functional: test_cli_diag_traceroute_sends_the_trace_route_rpc` | semantic | match | `[D]` `cli_diag_traceroute_dry_run.json` (synthesized, `oracle: false`); no oracle test. RE8 RT86 asserts the RPC and its dry-run shape. |
| cli | diag | `diag nslookup HOST [--dry-run]` → `nslookup` RPC or ack | `cli.py:1559 diag_nslookup`; pin: none | `commands.rs::run_diag_nslookup` | `-P functional: test_cli_diag_nslookup_sends_the_nslookup_rpc` | semantic | match | `[D]` `cli_diag_nslookup_dry_run.json` (synthesized, `oracle: false`); no oracle test. RE8 RT86 asserts the RPC and its dry-run shape. |
| cli | diag | `diag arping [--dry-run]` → `arping` RPC or ack | `cli.py:1568 diag_arping`; pin: none | `commands.rs::run_diag_arping` | `-P functional: test_cli_diag_arping_sends_the_arping_rpc` | semantic | match | `[D]` `cli_diag_arping_dry_run.json` (synthesized, `oracle: false`); no oracle test. RE8 RT86 asserts the RPC and its dry-run shape. |
| cli | diag | `diag dhcp-servers [--dry-run]` → `DhcpServerList` RPC or ack | `cli.py:1576 diag_dhcp_servers`; pin: none | `commands.rs::run_diag_dhcp_servers` | `-P functional: test_cli_diag_dhcp_servers_sends_the_dhcp_server_list_rpc` | semantic | match | `[D]` `cli_diag_dhcp_servers_dry_run.json` (synthesized, `oracle: false`); no oracle test. A write (`run_write`), owned by RE8 RT86, not a read; the dry-run shape is asserted. |
| cli | diag | `diag arp` → scalar ARP table rows | `cli.py:1584 diag_arp`; pin: none | `commands.rs::run_diag_arp` | `-P functional: test_cli_diag_arp` | semantic | match | `[C]`; `scalars` of each table (`cli.py:1588-1591`). `cli_diag_arp.json` is synthesized (`oracle: false`). |
| cli | diag | `diag speedtest [--servers] [--dry-run]` → speed test RPC or ack | `cli.py:1594 diag_speedtest`; pin: none | `commands.rs::run_diag_speedtest` | `-P functional: test_cli_diag_speedtest_sends_the_speed_test_rpc`; `-P functional: test_cli_diag_speedtest_servers_uses_the_list_method` | semantic | match | `[D]` `cli_diag_speedtest_dry_run.json` (synthesized, `oracle: false`); `SpeedTestGetServersList` or `speedTestClient` (`cli.py:1600-1601`). RE8 RT86 asserts both methods and the dry-run shape. |
| cli | diag | `diag speedtest-results` → last speed test status/history | `cli.py:1604 diag_speedtest_results`; pin: none | `commands.rs::run_diag_speedtest_results` | `-P functional: test_cli_diag_speedtest_results` | semantic | match | `[C]`; arbitrary nested history with floats (`cli.py:1608`). `cli_diag_speedtest_results.json` is synthesized (`oracle: false`). |
| **Total** | **8 leaves** | — | — | — | — | — | **8 match / 0 unverified** | `arp` and `speedtest-results` are read; the six write leaves landed with RE8. |

#### `system` leaves (5)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | system | `system reboot [--dry-run] [--yes]` → `{ok:true}`; without `--yes` exits 6 | `cli.py:1619 system_reboot`; pin: `ST:61 test_destructive_needs_yes` | `commands.rs::run_system_reboot` | `-P functional: test_cli_system_reboot_dry_run_matches_rt06_bytes_and_sends_nothing`; `-P functional: test_cli_system_reboot_with_yes_sends_one_reboot_action` (mocked, RE8.RT89) | byte | unverified | `[T] [D] [O]`; the oracle test uses a fake router and both target tests use the loopback fake modem (the mocked `--yes` test records exactly one POST). Operator-only; no agent executes the live command; the live proof waits until all epics are complete and the operator is onsite (`PINS.md:42-47`). |
| cli | system | `system factory-reset [--mode] [--dry-run] [--yes]` → `reinitialize`; exit 6 without `--yes` | `cli.py:1628 system_factory_reset`; pin: none | `commands.rs::run_system_factory_reset` | `-P functional: test_cli_system_factory_reset_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_system_factory_reset_mode_dry_run_matches_the_fixture`; `-P functional: test_cli_system_factory_reset_with_yes_sends_one_reinitialize`; `-P functional: test_cli_system_factory_reset_without_yes_exits_six_and_sends_nothing` | semantic | match | `[D] [O]` `cli_system_factory_reset_dry_run.json` and `cli_system_factory_reset_mode_dry_run.json` (synthesized, `oracle: false`); RE8 RT87 asserts the `reinitialize`, the `--mode` parameter and the exit-6 zero-send refusal. The live destructive action is operator-only. |
| cli | system | `system password --new ... [--old] [--dry-run] [--yes]` → `changeClearPassword`; exit 6 without `--yes` | `cli.py:1643 system_password`; pin: none | `commands.rs::run_system_password` | `-P functional: test_cli_system_password_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_system_password_old_flag_wins_over_the_configured_password`; `-P functional: test_cli_system_password_with_yes_sends_one_change_clear_password`; `-P functional: test_cli_system_password_without_yes_exits_six_and_sends_nothing` | semantic | match | `[D] [O]` `cli_system_password_dry_run.json` (synthesized, `oracle: false`); old password from config/env (`cli.py:1651-1652`). RE8 RT87 asserts the `changeClearPassword` and the exit-6 refusal. The live destructive action is operator-only. |
| cli | system | `system logs [--save] [--tail]` → download the log URI and write text | `cli.py:1667 system_logs`; pin: none | `commands.rs::run_system_logs` | `-P functional: test_cli_system_logs`; `-P functional: test_cli_system_logs_tail`; `-P functional: test_cli_system_logs_save` | semantic | match | `[C]`; no `@output_options`; raw text; non-deterministic timestamps; the second GET has no status check (`cli.py:1681`). `--save` writes mode 0600 and passes the redaction pass before write (target hardening; `DESIGN.md` §12.2); the log text is otherwise raw. `cli_system_logs.json` is synthesized (`oracle: false`). |
| cli | system | `system accounts` → `[{name,write[],read_only[]}]` | `cli.py:1692 system_accounts`; pin: none | `commands.rs::run_system_accounts` | `-P functional: test_cli_system_accounts` | semantic | match | `[C]`; arrays of strings (`cli.py:1696-1710`). `cli_system_accounts.json` is synthesized (`oracle: false`), so the tier is `semantic`: it proves the row's shape, not the oracle's bytes. |
| **Total** | **5 leaves** | — | — | — | — | — | **4 match / 1 unverified** | `logs` and `accounts` are read and `match`; `factory-reset`/`password` are `match` via RE8; `system reboot` stays `unverified` because only its mocked test exists — the live reboot is deferred until all epics are complete and the operator is onsite. |

### 4.4 Output, redaction, exit, config, session cache (17 rows)

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | output | `-o json` → compact JSON on stdout plus a trailing newline | `output.py:118`; pin: `ST:32 test_get_scalar`, `ST:37 test_hosts_active_only_and_fields` | `output.rs::render` | `-P functional: test_cli_get_output_json_compact`; `-P unit: test_out_json_compact_returns_exact_bytes` | semantic | match | Three conditions (§2.2); float repr unproven (RT04 corpus), so the tier stays `semantic`. RE0 RT16 promotes the json path plus the single trailing newline; the `-o` selector itself is RE6, whose functional test pins the compact bytes end to end. |
| cli | output | `-o pretty` → two-space-indented JSON on stdout | `output.py:97-98`; pin: none | `output.rs::render` | `-P unit: test_out_pretty` | semantic | match | Indentation is Python-specific (`DESIGN.md:386-388`), so the row asserts shape/content, never bytes (§7.2). RE6 RT62 implements the renderer and RT65 promotes the row. |
| cli | output | `-o jsonl` → one compact JSON row per line; a non-list is one row | `output.py:99-101`; pin: none | `output.rs::render_jsonl` | `-P unit: test_out_jsonl`; `-P unit: test_out_jsonl_non_list_is_one_row` | semantic | match | Same three conditions as compact JSON; float repr unproven (RT04 corpus), so the claim stays `semantic`. RE6 RT62 implements the renderer and RT65 promotes the row. |
| cli | output | `-o tsv` → header from the union of keys in first-seen order; tab/newline replaced in cells | `output.py:102-114`; pin: `ST:43 test_where_and_tsv` | `output.rs::render_tsv` | `-P unit: test_out_tsv`; `-P unit: test_out_tsv_cell_replaces_tab_and_newline` | semantic | match | Cell sanitising and key-union order are oracle-specific (`output.py:103-109`), a named semantic exclusion (§7.2). RE6 RT62 implements the renderer and RT65 promotes the row. |
| cli | output | `-o raw` → a string as-is; other values through the cell renderer | `output.py:115-116`; pin: none | `output.rs::render_raw` | `-P unit: test_out_raw` | semantic | match | Pass-through, a named semantic exclusion (§7.2). RE6 RT62 implements the renderer and RT65 promotes the row. |
| cli | output | errors → compact `{"error":{"type","message",...}}` on stderr plus a newline; `ensure_ascii=True` | `output.py:141-142`; pin: `ST:61`, `ST:70`, `ST:76` | `output.rs::render_error` | `-P unit: test_out_error_json_returns_exact_bytes`; `-P unit: test_out_error_escapes_non_ascii`; `-P unit: test_out_error_escapes_astral_character_as_surrogate_pair` | byte | match | ASCII escaping is the stderr side of condition (c); test with a non-ASCII message. The merged envelope uses type `auth`/`router`, carries the `code`/`xpath` extras from a router reply, and prints the raw router description as the message. RE0 RT16 promotes the byte surface; RE7 Phase 0 fixed the type and extra fields. |
| cli | output | redaction: key-suffix regex → `"***"`; exempt `""`, `_XMO_WRITE_ONLY_`, `_XMO_UNDEFINED_WRITE_ONLY_`; strings only; unless `--show-secrets` | `output.py:8-21`, `:130-131`; pin: `ST:100 test_secrets_redacted` | `output.rs::redact` | `-P unit: test_redact_key_suffix`; `-P unit: test_redact_sentinels`; `-P unit: test_redact_strings_only` | byte | match | Preserve the regex, `"***"`, and the sentinels verbatim (`source-inventory.md:117-119`). RE6 RT62 implements redaction and RT65 promotes the row: the key suffixes, the three exempt sentinels, and the strings-only rule are each asserted. RE8 adds `RD-10` (target hardening): a write preview also redacts `parameters.value` for a secret-suffixed xpath, which the key-suffix rule cannot see, and no other preview byte changes. |
| cli | output | filter `-w` → keep list rows matching all predicates: `key=val`, `key!=val`, `key~substr`, `key>n`, `key<n` | `output.py:47-82`, `:132`; pin: `ST:43` | `output.rs::filter_rows` | `-P unit: test_where_filter`; `-P unit: test_where_bad_expression_is_usage` | semantic | match | Numeric comparisons use `float` (`output.py:72-75`); booleans/None are `json.dumps` (`:62`). RE6 RT65 promotes the row: all five operators, case-insensitive `=`/`!=`/`~`, AND semantics, and the usage error are asserted. |
| cli | output | limit `-n` → truncate list rows only | `output.py:133-134`; pin: `ST:94` | `output.rs::limit_rows` | `-P unit: test_limit_rows` | semantic | match | Non-lists are unchanged. RE6 RT65 promotes the row. |
| cli | output | project `-f` → keep dotted paths; list indexes allowed | `output.py:37-44`, `:135`; pin: `ST:37` | `output.rs::project_fields` | `-P unit: test_project_fields`; `-P unit: test_project_missing_is_null` | semantic | match | Missing paths become `None` (`output.py:24-34`). RE6 RT65 promotes the row. |
| cli | exit | exit codes `0..7`: 0 success, 1 unexpected (defined, unwired), 2 usage, 3 auth, 4 router, 5 network, 6 confirmation, 7 not found | `cli.py:37`, `:208-230`, `:46-47`, `:135-140`, `:460`; pin: `ST:61`, `ST:70`, `ST:76` | `exit.rs::exit_code` | `-P unit: test_exit_map`; `-P unit: test_exit_unexpected_one_is_unwired` | byte | match | Code 1 is the I/O-failure path: a stdout or stderr write that fails for any reason other than a closed pipe returns 1 (`main.rs::write_run_output`), and no `CliError`/`ApiError` variant maps to 1. RE6 RT63 defines it and RT65 pins every variant in `test_exit_map`. |
| cli | config | one file: `--config`, else `$XDG_CONFIG_HOME/sagemcom/config.toml`, else `~/.config/sagemcom/config.toml`; the file is the only source of a setting; `--host`/`--user`/`--password` override for one run and never write; `-o` is per-command presentation | none (the oracle's flags > env > `.env` > `cli.toml` chain is deliberately replaced under `RD-11`) | `config.rs::resolve`; `config.rs::resolve_path`; `commands/config.rs` | `-P unit: test_config_resolve_uses_xdg_before_home`; `-P unit: test_config_resolve_falls_back_to_home`; `-P unit: test_config_resolve_explicit_path_loads_config`; `-P unit: test_config_resolve_user_and_password_flags_override`; `-P unit: test_config_resolve_output_flag_is_not_written_to_config`; `-P unit: test_config_resolve_never_writes_the_file`; `-P functional: test_config_set_round_trips_through_the_file`; `-P functional: test_cli_empty_config_password_exits_eight` | semantic | fixed | The 1.3.0 configuration change removes the environment and the old `cli.toml`/`daemon.toml`/`.env` layers and records the one-file decision as ADR-008: no environment variable sets a setting, and a missing file, loose mode, unknown key, newer `schema_version` or empty required key exits 8. `modem.host`, `modem.user` and `modem.password` have no defaults. Tests build a temporary file and pass `--config`. |
| cli | cache | session cache under `$XDG_CACHE_HOME` or `~/.cache`, mode 0600, content `{session_id,nonce,request_id,created}`, no TTL, no lock | `sr_client.py:118-120`, `:123-128`, `:153-155`, `:162-184`; pin: `SC:20`, `SC:26` | `cache.rs::SessionCache` | `-P unit: cache_key_hmac`; `-P unit: cache_roundtrip`; `-P unit: cache_reloads_after_new_instance`; `-P unit: cache_mode_0600` | semantic | fixed | `RD-2`: the file name uses keyed HMAC instead of the oracle's password-verifier derivation (`ADR-010`, `ARCHITECTURE.md:429-438`); the content, the 0600 mode and the restart re-read are unchanged. RE6 RT64 implements the cache and RT65 promotes the row; `cache_reloads_after_new_instance` proves the file survives a restart. The daemon-never-reads-the-cache claim is proof by crate graph (the daemon has no CLI dependency), not a runtime test. |
| cli | root | global flags `-o/-f/-w/-n/--show-secrets/--no-cache/--password/--host/--user/--config` accepted globally and after the subcommand; `--dry-run`/`--yes` are root-global here, where the oracle attaches them per write command (a recorded superset) | `cli.py:59-93`, `:236-244`; pin: `ST:38` (`-f` after `hosts`), `ST:44` (`-o tsv` after `hosts`) | `cli.rs::GlobalArgs`; `config.rs::ConfigFlags` | `-P functional: test_cli_global_flag_after_subcommand`; `-P functional: test_cli_root_help_lists_output_flags`; `-P unit: test_cli_config_flags_carry_host_user_and_password`; `-P unit: test_cli_config_flags_carry_config_path_and_output`; `-P unit: test_cli_config_flags_default_to_none`; `-P unit: test_cli_config_setting_flags_are_only_host_user_password`; `-P unit: test_cli_removed_ca_cert_flag_is_usage_error` | semantic | match | Click callbacks mutate the root context (`cli.py:53-56`); the Rust equivalent is `clap` global args plus shared state. The 1.3.0 change keeps only `--host`, `--user` and `--password` as per-invocation setting overrides; `--config` selects the file and `-o`/`-f`/`-w`/`-n` shape the output. `--timeout`, `--min-request-interval-ms`, `--socket`, `--ca-cert`, `--insecure`, `--env-file` and `--log-file` are removed; the matching settings live in `config.toml`. Root-global `--yes`/`--dry-run` remain a recorded superset. |
| cli | root | destructive commands require `--yes`; without it exit 6 and send nothing | `cli.py:100-101`, `:129-140`, `:459-460`; pin: `ST:61` | `commands.rs::confirm` | `-P functional: test_cli_delete_without_yes_exits_six_and_sends_nothing`; `-P functional: test_cli_host_forget_without_yes_exits_six_and_sends_no_delete`; `-P functional: test_cli_dhcp_unreserve_without_yes_exits_six_and_sends_no_delete`; `-P functional: test_cli_portfw_rm_without_yes_exits_six_and_sends_nothing`; `-P functional: test_cli_rpc_reboot_without_yes_exits_six_and_sends_nothing`; `-P functional: test_cli_system_factory_reset_without_yes_exits_six_and_sends_nothing`; `-P functional: test_cli_system_password_without_yes_exits_six_and_sends_nothing`; `-P functional: test_cli_batch_destructive_without_yes_exits_six_and_sends_nothing` | semantic | match | `[O]` Applies to `delete`, `batch`, `rpc reboot/reinitialize`, `system reboot/factory-reset/password`, and the delete leaves. RE8 RT81/RT82/RT83/RT85/RT87 give each path its exit-6 zero-send test, and the shared helper `assert_missing_yes_exits_six_and_sends_nothing` holds the assertion once. Operator-only; no agent executes the live command; the live proof waits until all epics are complete and the operator is onsite. |
| cli | root | `--dry-run` → `{dry_run:true,actions:[...]}` and sends no write | `cli.py:129-133`; pin: `ST:55 test_dry_run_sends_nothing` | `commands.rs::run_write` | `-P functional: test_cli_set_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_batch_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_diag_ping_dry_run_matches_the_fixture_and_sends_nothing`; `-P functional: test_cli_system_reboot_dry_run_matches_rt06_bytes_and_sends_nothing` | semantic | match | Two dry-run classes. A resolver leaf still sends the single oracle-mandated read that resolves its identifier, so its test asserts zero **write** actions (the shared `assert_no_write_actions` helper), not zero requests. A pure write sends no request at all and asserts zero requests (`assert_no_requests`). Every write row compares its committed `cli_*_dry_run.json` fixture as parsed JSON; `system reboot` is the sole `byte` dry-run, compared against the RT06 literal. |
| cli | output | `--show-secrets` disables redaction only | `output.py:130`; pin: `ST:100` | `output.rs::emit` | `-P unit: test_show_secrets_bypasses_redaction_only` | byte | match | No other pipeline change. RE6 RT62 scopes the bypass to redaction and RT65 promotes the row. |
| **Total** | **17 rows** | — | — | — | — | — | **16 match / 1 fixed / 0 unverified** | The output pipeline is the highest-leverage byte surface; float repr keeps `pretty`/`tsv`/`raw` semantic (§7.2). RE6 promotes eleven more rows (four formats, redaction, filter, limit, project, exit codes, global flags, `--show-secrets`) and fixes the cache under `RD-2`; RE8 promotes the `--yes` and `--dry-run` write gates. |

**Target-only CLI surface (not an oracle row; excluded from the 156 oracle total).** The oracle
exposes only `verify_ssl`; these flags are new surface and change no oracle bytes.

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | config | `connection.ca_cert` adds a PEM trust anchor and `connection.verify_tls = false` disables certificate verification; both are settings in `config.toml`, not flags | none (target-only; the oracle seam is `verify_ssl`) | `schema.rs::ConnectionConfig`; `validate.rs`; `config.rs::ResolvedConfig` | `-P unit: test_keys_set_then_get_connection_ca_cert`; `-P unit: test_keys_set_then_get_connection_verify_tls`; `-P unit: test_cli_removed_ca_cert_flag_is_usage_error` | semantic | match | The 1.3.0 change removes `--ca-cert`/`--insecure`; the keys are set with `sagemcom config set connection.ca_cert <path>` and `sagemcom config set connection.verify_tls false`. Not part of the oracle cutover gate. |

### 4.5 Raw-action primitives (12 rows)

The CLI needs raw get/set/add/delete/RPC with partial results. The library exposes one primitive with
policy flags; the CLI is the only consumer of the saltrouter-compatible semantics (`DESIGN.md:501-539`).

| area | module | contract | python_oracle (file:symbol; pinning test) | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|---|
| cli | action | `action(method, xpath?, parameters?, **extra)` → `{method, xpath?, parameters?}`; insertion order is the wire order; ids assigned at send | `sr_client.py:88-96`, `:201-203`; pin: `SC:8` (fake router parses), `SC:62` | `action.rs::Action` | `-P unit: action_shape` | byte | match | No per-key sorting; `xpath`/`parameters` are omitted when absent. The shared legacy envelope sends `id` first (`python-sagemcom-api client.py:676`); the saltrouter builder appends it last, so the pre-send builder omits `id` and the envelope assigns it (documented deviation). |
| cli | action | `set_action(xpath, value)` → `{"method":"setValue","xpath":...,"parameters":{"value":value}}` | `sr_client.py:103-104`; pin: none | `action.rs::Action::SetValue` | `-P unit: action_set_value` | byte | match | The value is not stringified by the CLI builder; the oracle sends the parsed JSON value (`cli.py:392`). |
| cli | action | `add_action(xpath, value, uid?)` → `addChild` with optional `uid` | `sr_client.py:107-111`; pin: none | `action.rs::Action::AddChild` | `-P unit: action_add_child`; `-P unit: action_add_child_without_uid` | byte | match | `uid` is only present when supplied. |
| cli | action | `delete_action(xpath)` → `{"method":"deleteChild","xpath":...}` | `sr_client.py:114-115`; pin: none | `action.rs::Action::DeleteChild` | `-P unit: action_delete_child` | byte | match | No parameters. |
| cli | action | `request(actions)` → positional results `{xpath,method,ok,value/parameters/error}`; auto-login; one re-login + retry on a session error; request-level auth clears the session and raises | `sr_client.py:245-272`; pin: `SC:8`, `SC:15`, `SC:26` | `client.rs::execute_actions` | `-P unit: request_partial_results`; `-P unit: request_session_relogin`; `-P unit: request_level_error_aborts_batch`; `-P unit: request_short_reply_is_protocol` | semantic | fixed | A request-level error aborts the batch; an action-level error sets `ok=false` and leaves siblings (`sr_client.py:266-272`). The batch uses one attempt (`RetryPolicy::None`), like the oracle. `fixed` under `RD-8`: a short reply is a typed `Protocol` error, not the oracle's silent `zip` truncation. |
| cli | action | `_parse_action` → callback-level error takes precedence over the action error; `getValue` unwraps; other methods return `parameters`; capability is attached | `sr_client.py:274-299`; pin: `SC:51`, `SC:57` | `action.rs::parse_outcome` | `-P unit: parse_action_callback_error` | semantic | match | The specific description is in the callback result (`sr_client.py:280-287`). |
| cli | action | `getValue` multi-node predicate → one callback per match; one value → scalar, many → list | `sr_client.py:291-294`; pin: `SC:41 test_multi_match_predicate_returns_list` | `action.rs::ActionOutcome.value` | `-P unit: get_value_multi_match` | semantic | match | The Python-oracle `get_values_by_xpaths` returns one scalar per xpath (`client.py:685`); the saltrouter primitive returns a list. |
| cli | action | `unwrap_value` → strip a single-key `{Leaf: value}`; multi-key dicts unchanged | `sr_client.py:343-347`; pin: `SC:67 test_unwrap_and_lenient_json` | `action.rs::unwrap_value` | `-P unit: unwrap_value`; `-P unit: unwrap_value_multi_key_unchanged` | byte | match | Pure function; exact scalar result. |
| cli | action | `parse_json` → strict JSON, then retry after removing trailing commas | `sr_client.py:350-358`; pin: `SC:67` | `transport.rs::parse_json_lenient` | `-P unit: parse_json_lenient`; `-P unit: parse_json_lenient_single_pass` | semantic | match | Some firmware emits trailing commas; the retry is one non-overlapping pass, like the oracle's `re.sub`. |
| cli | action | `rpc(xpath, method, parameters?)` → one action; `reboot` forces `{"source":"GUI"}` | `sr_client.py:328-331`; pin: `SC:62 test_rpc_reboot_forces_gui_source` | `action.rs::Action::Rpc`; `commands.rs::run_rpc` | `-P unit: rpc_keeps_caller_parameters`; `-P functional: test_cli_rpc_reboot_dry_run_sends_nothing`; `-P functional: test_cli_rpc_reboot_without_yes_exits_six_and_sends_nothing` | byte | match | `[O]` The source override belongs in the CLI command, not the generic primitive (`DESIGN.md:531-532`). RE5 proves the primitive keeps caller parameters; RE8 RT82 proves `commands.rs::run_rpc` forces `{"source":"GUI"}` in the dry-run fixture and gates `--yes`. Operator-only; no agent executes the live command; the live proof waits until all epics are complete and the operator is onsite. |
| cli | action | `get_many({name:xpath})` → `{name:value}` in chunks of 90; default `raise_on_error=false`; a failed xpath → `None` | `sr_client.py:305-314`; pin: `SC:46 test_get_many_tolerates_errors` | `client.rs::get_many` | `-P unit: get_many_chunks`; `-P unit: get_many_records_failure_as_none` | semantic | match | The 90 chunk size is an oracle constant; request count is observable. |
| cli | action | `getValue` capability is passed through as `result["capability"]` | `sr_client.py:295-296`; pin: `SC:57 test_capability_is_returned` | `action.rs::ActionOutcome.capability` | `-P unit: capability_passthrough` | semantic | match | Used by `describe` (`cli.py:354-371`). |
| **Total** | **12 rows** | — | — | — | — | — | **11 match / 1 fixed / 0 unverified** | The primitive is the CLI escape hatch; its byte surface is the action/envelope shape, its semantic surface is the session/partial-error behavior. `request(actions)` is `fixed` under `RD-8` (a short reply is refused, not silently truncated); the `rpc` row's CLI half landed with RE8 RT82. |

### 4.6 CLI totals

| Matrix | Rows | `match` | `fixed` | `mismatch` | `unverified` |
|---|---:|---:|---:|---:|---:|
| Groups | 10 | 10 | 0 | 0 | 0 |
| Top-level leaves | 23 | 22 | 1 | 0 | 0 |
| `host` leaves | 4 | 4 | 0 | 0 | 0 |
| `wifi` leaves | 9 | 9 | 0 | 0 | 0 |
| `dhcp` leaves | 5 | 5 | 0 | 0 | 0 |
| `portfw` leaves | 5 | 5 | 0 | 0 | 0 |
| `dmz` leaves | 3 | 3 | 0 | 0 | 0 |
| `firewall` leaves | 3 | 3 | 0 | 0 | 0 |
| `ddns` leaves | 2 | 2 | 0 | 0 | 0 |
| `upnp` leaves | 3 | 3 | 0 | 0 | 0 |
| `diag` leaves | 8 | 8 | 0 | 0 | 0 |
| `system` leaves | 5 | 4 | 0 | 0 | 1 |
| Output/exit/config/cache | 17 | 15 | 2 | 0 | 0 |
| Raw-action primitives | 12 | 11 | 1 | 0 | 0 |
| **CLI total** | **109** | **104** | **4** | **0** | **1** |
| **Leaf total** | **70** | **68** | **1** | **0** | **1** |

The 70 leaf rows are the command-tree completeness gate: every leaf in `cli.py` has a row, a target
symbol, a named test, and an evidence marker. RE7 registered and tested 33 read leaves (16 top-level
plus 17 group leaves); RE8 landed the 35 write leaves, so the leaf total is 68 `match`, one `fixed`
(`paths`, `RD-9`) and one `unverified` (`system reboot`, whose mocked test is green but whose live
half is operator-only).
`login`/`logout` are `match`. `paths` is one of the 33 read leaves but its row is `fixed` under
`RD-9` (the catalog is not bundled, so only the typed refusal is ported). A leaf with no fixture and
no gate test is `unverified` and blocks cutover.

### 4.7 Extensions (beyond oracle)

The v1.4.0 release adds modem controls that exist only in the target; the pinned Python oracles
have no equivalent commands or fields. They are **extensions**, not oracle rows: they do not change
any oracle row, status or total (the matrix stays 156 oracle rows = 137 `match` + 6 `fixed` +
0 `mismatch` + 13 `unverified`). They share the existing `-o`/`--color`, `--dry-run`, `--yes` and
write-gate machinery. The read-only describe fixture is `fixtures/describe-additional.json`
(46 leaves across seven sections); the leaves are listed in `docs/source-inventory.md` §E.

| Extension command | Contract | XPaths | Tests |
|---|---|---|---|
| `wifi steering show` | Read `Device/WiFi/BandSteering`; projection `enable`, `status`, `bsd_scheme`, `bss_transition`, `legacy_band_steering`, `bounce_detection{window_time,counts,dwell_time}`, `phy_rate`, `airtime_slowest_link`, `message_level_debug` | `Device/WiFi/BandSteering` | `-P functional: test_cli_wifi_steering_show`; `-P unit: test_band_steering_row_projects_the_wire_fields` |
| `wifi steering set` | Write `Enable` and the BSD leaves with `setValue`; flags `--enable`/`--disable`, `--bsd-scheme N`, `--bss-transition on\|off`, `--legacy-band-steering on\|off`, `--bounce-window N`, `--bounce-counts N`, `--bounce-dwell N`, `--phy-rate N`, `--slowest-link-airtime N`, `--debug on\|off`; `status` is read-only and may lag `enable` until the Wi-Fi stack reloads; never reboots | `Device/WiFi/BandSteering/Enable`; `Device/WiFi/BandSteering/BsdParameters/{BsdScheme,BSSTransition,LegacyBandSteering,PhyRate,AirtimeSlowestLink,MessageLevelDebug}`; `.../BounceDetection/{WindowTime,Counts,DwellTime}` | `-P functional: test_cli_wifi_steering_set_sends_the_changes`; `-P functional: test_cli_wifi_steering_set_dry_run_previews_and_sends_nothing`; `-P unit: test_band_steering_set_actions_builds_every_option_in_order` |
| `wifi mac-filter show AP` | Resolve AP alias or network identifier to an access-point alias; projection `mode` and `mac_addresses` | `AccessPoint[Alias="<ap>"]/MACFiltering/{Mode,MACAddresses}` | `-P functional: test_cli_wifi_mac_filter_show`; `-P functional: test_cli_wifi_mac_filter_show_accepts_network_identifier` |
| `wifi mac-filter set AP` | Flags `--mode disabled\|blacklist\|whitelist` (case-insensitive, written uppercase) and `--add MAC...` / `--remove MAC...` / `--clear` (clear conflicts with add/remove); MACs normalised to lower-case colon form; reads the current list and writes the whole updated JSON array with `setValue`; no `deleteChild` or `--yes` | `AccessPoint[Alias="<ap>"]/MACFiltering/{Mode,MACAddresses}` | `-P functional: test_cli_wifi_mac_filter_set_updates_mode_and_addresses`; `-P functional: test_cli_wifi_mac_filter_set_clear_writes_empty_array`; `-P functional: test_cli_wifi_mac_filter_set_dry_run_sends_no_write`; `-P unit: test_mac_filter_actions_add_normalises_and_dedupes` |
| `wifi radio-advanced RADIO` | Read the 12 advanced radio leaves; projection `auto_channel_refresh_period`, `extension_channel`, `guard_interval`, `beacon_period`, `dtim_period`, `fragmentation_threshold`, `rts_threshold`, `retry_limit`, `long_retry_limit`, `preamble_type`, `packet_aggregation_enable`, `mcs` | `Radio[Alias="<radio>"]/{AutoChannelRefreshPeriod,ExtensionChannel,GuardInterval,BeaconPeriod,DTIMPeriod,FragmentationThreshold,RTSThreshold,RetryLimit,LongRetryLimit,PreambleType,PacketAggregationEnable,MCS}` | `-P functional: test_cli_wifi_radio_advanced`; `-P unit: test_radio_advanced_row_projects_every_leaf` |
| `wifi set` new flags | `--wmm on\|off`, `--uapsd on\|off`, `--direct-multicast on\|off` preserve the existing `wifi set` actions and append `WMMEnable`, `UAPSDEnable`, `DirectMulticast` | `AccessPoint[Alias="<ap>"]/{WMMEnable,UAPSDEnable,DirectMulticast}` | `-P functional: test_cli_wifi_set_ap_extras_sends_the_ap_flags`; `-P functional: test_cli_wifi_set_ap_extras_dry_run_sends_no_write` |
| `wifi radio-set` new flags | `--auto-channel-refresh N`, `--extension-channel auto\|above\|below`, `--guard-interval <enum>`, `--beacon-period N`, `--dtim-period N`, `--frag-threshold N`, `--rts-threshold N`, `--retry-limit N`, `--long-retry-limit N`, `--preamble short\|long\|auto`, `--packet-aggregation on\|off`, `--mcs N` (`-1` valid); enums canonicalise to the wire spelling and numeric options validate before sending | `Radio[Alias="<radio>"]/{AutoChannelRefreshPeriod,ExtensionChannel,GuardInterval,BeaconPeriod,DTIMPeriod,FragmentationThreshold,RTSThreshold,RetryLimit,LongRetryLimit,PreambleType,PacketAggregationEnable,MCS}` | `-P functional: test_cli_wifi_radio_set_advanced_settings_sends_the_actions`; `-P functional: test_cli_wifi_radio_set_advanced_dry_run_sends_nothing` |
| `host block` / `unblock` / `hide` / `unhide` | Resolve the identifier to a host uid; `host block IDENT --hours N` (`--hours` required `u32`) writes `UnblockHoursCount = N`, `host unblock` writes `0`, `host hide` writes `Hidden = true`, `host unhide` writes `Hidden = false`; the commands document only the leaf they write; `host show` remains the raw host object and already carries `UnblockHoursCount`, `BlacklistStatus` and `Hidden` | `Host[@uid="<uid>"]/{UnblockHoursCount,Hidden}` | `-P functional: test_cli_host_block_writes_unblock_hours_count`; `-P functional: test_cli_host_unblock_writes_zero`; `-P functional: test_cli_host_hide_writes_true`; `-P functional: test_cli_host_unhide_writes_false`; `-P functional: test_cli_host_show_keeps_control_fields` |
| `firewall set` | `--port-scan-detection on\|off` and `--block-fragmented on\|off` write the two firewall leaves; at least one option is required | `Device/Firewall/{PortScanDetection,BlockFragmentedIPPackets}` | `-P functional: test_cli_firewall_set_sends_both_flags`; `-P functional: test_cli_firewall_set_dry_run_sends_nothing`; `-P unit: test_firewall_set_actions_projects_every_option` |
| `time set` | Existing `time` read stays unchanged; `time set` supports `--enable`/`--disable`, repeatable `--server N HOST` (`N` 1..=5, host non-empty, duplicate number rejected, actions sorted by server number), `--timezone POSIX_TZ` and `--sync-interval N` | `Device/Time/{Enable,NTPServer1..NTPServer5,LocalTimeZone,NTPSyncInterval}` | `-P functional: test_cli_time_set_sends_the_changes`; `-P functional: test_cli_time_set_dry_run_previews_and_sends_nothing`; `-P unit: test_time_set_actions_builds_every_option_in_order` |
| `dns` read additive field | `dns` keeps `hostnames`, `local_domains`, `servers` and `relay`; it adds `forwardings: [{uid, server, enable}]` from `Relay/Forwardings/Forwarding` | `Device/DNS/Relay/Forwardings/Forwarding[@uid="<uid>"]/{DNSServer,Enable}` | `-P functional: test_cli_dns_read_human_default_renders_forwardings`; `-P unit: test_dns_row_forwardings_accept_lowercase_fields_and_direct_list` |
| `dns set` | `--relay-enable`/`--relay-disable`, `--client-enable`/`--client-disable`, `--cache-size N`, `--forward-uid UID` with `--forward-server IP` (1 to 45 characters) and/or `--forward-enable`/`--forward-disable`, and `--forward-remove UID` (sends `deleteChild` and requires `--yes` unless `--dry-run`); adding a forwarding entry is not supported; distinct from `dhcp set --dns` | `Device/DNS/Relay/Enable`; `Device/DNS/Client/Enable`; `Device/DNS/Relay/CacheSize`; `Device/DNS/Relay/Forwardings/Forwarding[@uid="<uid>"]/{DNSServer,Enable}` | `-P functional: test_cli_dns_set_sends_the_changes`; `-P functional: test_cli_dns_set_dry_run_sends_nothing`; `-P functional: test_cli_dns_set_forward_remove_without_yes_exits_six_and_sends_nothing`; `-P functional: test_cli_dns_set_forward_remove_with_yes_sends_delete_child`; `-P unit: test_dns_set_actions_builds_global_and_forward_actions_in_order` |

The existing oracle rows for `wifi set`, `wifi radio-set`, `host show`, `firewall show`, `time`,
`dns`, and their groups remain `match` with the same contracts; the extension flags and the additive
`forwardings` field do not change any oracle byte surface.

---

## 5. Fixtures and the capture-and-promotion procedure

### 5.1 Committed fixture inventory

Root: `fixtures/python-sagemcom-api/` (`PINS.md:29-34`). The manifest records 90 files: 11 oracle
fixtures copied from the oracle's `tests/fixtures/` (MIT test data), one live-readonly capture
(`wan_ip_data.json`), and 78 synthesized files (`oracle: false`): the API shapes (§5.6), the RE7 CLI
read leaf fixtures, the RE8 write `--dry-run` shape captures, and the 19 dry-run fixtures added by
the post-merge audit. SHA-256 is
recorded for every file; `manifest.json` is the sole registry and `fixtures-verify.sh` rejects an
extra or changed file (§5.3 step 3, §8 item 2).

| Fixture | Bytes | SHA-256 | Source assertion | Kind | Rows it serves |
|---|---:|---|---|---|---|
| `login_success.json` | 658 | `7f98cd16537c5c470b08bde706e6c3d4ddd48465ebc8c0d889444972f23c3f4b` | `PT test_client_basic.py:229 test_login_success` | oracle | `login`, `logout`, envelope |
| `login_auth_error.json` | 604 | `8239671a24b938870f08636553eea702580c0d126b48e0f43d429080fb1ea0c3` | `PT test_client_basic.py:258 test_login_authentication_error` | oracle | `login`, `XMO_AUTHENTICATION_ERR` |
| `login_invalid_session.json` | 136 | `bcc6e0cb49e6b336e3fd1223b078f210deb5beb17eb74763fd7ad502ce689298` | `PT test_client_basic.py:1208`, `:1225` | oracle | session reset, `XMO_INVALID_SESSION_ERR` |
| `login_retry_error.json` | 361 | `deaab67bb18e62c9ab82679f13589815e38769615823156576ee455a24d082f6` | `PT test_client_basic.py:1246`; `PT test_encryption_method.py:11` | oracle | `get_encryption_method`, lockout map |
| `xpath_value.json` | 1965 | `d9c92530069dc9584ee58d7d8ab82a99dc1a58246344611737e69a635920c316` | `PT test_client_basic.py:285 test_get_value_by_xpath_url_encoding` | oracle | `get_value_by_xpath` |
| `xpath_invalid_path.json` | 617 | `4c8e6676a6aaffd0bfc72be8754d83f6c28c9b9f08538a1ea62b7b7ae5af736e` | `PT test_client_basic.py:323 test_get_value_by_xpath_invalid_path` | oracle | `XMO_INVALID_PATH_ERR` |
| `xpath_unknown_path_error.json` | 362 | `da1fb51e254e86c0cd8af342f10aabfe30be27c485c04e563b78c87f40170664` | `PT test_client_basic.py:997`, `:1015` | oracle | suppression, `XMO_UNKNOWN_PATH_ERR` |
| `xpaths_mixed_errors.json` | 840 | `806b3088471a414324a0741fa558e1d0c99290ac69bc0b540d69d9c8f0fde4f2` | `PT test_client_basic.py:1056` | oracle | `get_values_by_xpaths` |
| `device_info.json` | 37654 | `9617e4f235533b15d8b8d82fec28690671ab76f8ee60ac8529778aba712f7c34` | **none** (`PTC:56` defines it, no test uses it) | oracle | `get_device_info` (unproven) |
| `device_info_fallback_partial.json` | 2721 | `a969ae0e9d293eebd3cbb81d67a3824db8cf0af4c6db94cc827f86667b3a9093` | `PT test_client_basic.py:1108`, `:1255` | oracle | `get_device_info` fallback |
| `hosts.json` | 4431 | `3af43eea8bab154b5db4329cdf4fca903054565bf8b9496310ae31281e821a6b` | **none** (`PTC:62` defines it, no test uses it) | oracle | `get_hosts` (unproven) |

Two committed fixtures are **not oracles by themselves**: `device_info.json` and `hosts.json` are
defined in the conftest but no test asserts them. The capture harness must add the missing
source-side assertion before either fixture can support a `match` row. This is a finding, not an
edit to the oracle.

### 5.2 Capture harness rules

The agent-safe harness is `scripts/capture/live-read.sh` in the target repo; it performs read-only
captures against the modem and never imports or edits the oracle. (An oracle-importing capture tool
is not part of this repo.) It must obey all of the following:

1. **Read-only source.** Never edit `vendor/python-sagemcom-api`, `vendor/saltrouter-cli`, their
   tests, their fixtures, or their dependency locks. Do not commit a monkeypatch into the oracle.
   The harness may implement its own assertions and a fake transport; it may not modify the oracle's
   tests to make a capture pass.
2. **Assert on the source side before writing.** The harness calls the oracle method, asserts the
   returned value/model and the captured request shape, and writes the fixture only after the
   assertion passes. A fixture is a proven source output, not a snapshot of a crash.
3. **In-process where a seam exists.** Drive `SagemcomClient`/`XmoClient` in-process so the clock,
   session id, nonce, port, HTTP opener, and command runner can be injected. A subprocess-only
   capture cannot reach the nonce/session seams.
4. **No hand-copied fixtures.** A human transcription is not an oracle. A fixture must be produced by
   the harness from the pinned source or by a read-only live call, and the manifest records which.
5. **No self-asserting target test.** The target test compares against the committed fixture, never
   against a value the target itself produced. A target round-trip proves determinism, not parity.

### 5.3 The procedure, from a clean checkout

**Step 1 — Pin.** `git -C vendor/python-sagemcom-api describe --tags --exact-match` must be
`v1.6.0`; both `rev-parse HEAD` values must match §1.1; `git status --porcelain` must be empty in
both vendor trees. If either is dirty, stop: a dirty tree cannot prove anything.

**Step 2 — Isolate the oracle.** Create a temporary worktree or copy outside `vendor/` and sync its
locked environment:

```sh
git -C vendor/python-sagemcom-api worktree add /tmp/oracle-api 3759c4c7c9d17a7d104587655f59173128aa16d1
uv sync --frozen --project /tmp/oracle-api
git -C vendor/saltrouter-cli worktree add /tmp/oracle-cli 2a1303c0e5c1b9fd779a87623be5ab954aae6255
uv sync --frozen --project /tmp/oracle-cli
```

`--frozen` uses each tree's `uv.lock`; do not bump a dependency. The worktree isolates the
`.venv` from the pinned tree.

**Step 3 — Capture and assert.** Run the harness for one case at a time. The harness asserts the
source-side contract, then writes one fixture and one manifest entry. A read-only live capture
example (the committed harness; `--dry-run` proves the command list without contacting anything):

```sh
./scripts/capture/live-read.sh --dry-run
./scripts/capture/live-read.sh --selftest
```

An oracle-importing capture (running the pinned Python method and recording its reply) is a separate,
operator-run activity; this repo ships no such tool, and none is invented here.

The manifest entry records at least:

```json
{
  "schema": 1,
  "pin": {
    "python-sagemcom-api": "3759c4c7c9d17a7d104587655f59173128aa16d1",
    "saltrouter-cli": "2a1303c0e5c1b9fd779a87623be5ab954aae6255"
  },
  "fixtures": {
    "login_success.json": {
      "sha256": "7f98cd16537c5c470b08bde706e6c3d4ddd48465ebc8c0d889444972f23c3f4b",
      "bytes": 658,
      "kind": "oracle",
      "capture": "PYTHONPATH=/tmp/oracle-api uv run --project /tmp/oracle-api python tools/capture/api_cases.py --case login_success",
      "source_assertion": "tests/unit/test_client_basic.py:229",
      "tier": "byte"
    }
  }
}
```

`kind` is `oracle` (source test/harness), `live-readonly` (a read-only live call), or
`synthesized` (a shape fixture with no oracle; it cannot flip a `match` row). `manifest.json` exists
and records all 90 fixtures; `scripts/fixtures-verify.sh` verifies them offline.

**Step 4 — Verify offline.** `scripts/fixtures-verify.sh` reads the manifest, recomputes SHA-256 for
every fixture, fails on mismatch, missing, or extra files, and makes no network call. The script
exists and is owned by `CI-AND-RELEASE.md` §4.8.

**Step 5 — Test and flip.** The target test reads the committed fixture and compares at the declared
tier. It lives in the gate (`-P unit`, `-P functional`, `-P integration`, or `-P smoke`). The row
flips to `match` in the **same PR** that lands the test, and only if the test is in the gate. A
`match` written ahead of a green gate test is a false green.

**Step 6 — Re-capture on drift.** Any change to source behaviour, the pinned commit, the pinned
toolchain, or a shipped payload that feeds a fixture marks the affected rows stale, re-runs the
capture, and updates the rows and the plan documents in the same change. A changed pin is a
`PARITY.md` re-baseline, never a silent bump (`PINS.md:27`).

### 5.4 Agent-safe captures (non-disruptive)

These are the only live captures an agent may run. Use a rotated/test password and a non-secret
`getValue` target.

| Capture | Oracle call | Source-side assertion | Fixture |
|---|---|---|---|
| `logIn` (SHA512) | `SagemcomClient.login()` or `saltrouter login` (`client.py:555-573`, `sr_client.py:213-235`) | returns `True`; session id/nonce non-null; request has one `logIn` action and the expected digest | `login_success.json`, `login_auth_error.json` |
| `getValue` (non-secret) | `get_value_by_xpath("Device/DeviceInfo/ModelName")` or `saltrouter get` (`client.py:642-651`, `cli.py:319-332`) | returns the expected value; request xpath is percent-encoded with `/=[]'@"` | `xpath_value.json` |
| WAN status | `get_value_by_xpath('Device/IP/Interfaces/Interface[Alias="IP_DATA"]')` or `saltrouter wan` (`cli.py:880-917`) | the projected `status/ifname/ipv4/ipv6/stats` fields match `cli.py:892-916` | `wan_ip_data.json` (committed, `kind: live-readonly`) |
| `--dry-run` reboot | `saltrouter system reboot --dry-run` (`cli.py:1619-1625`) | stdout is `{"dry_run":true,"actions":[...]}` and no client/transport is constructed (`cli.py:129-133`) | `cli_system_reboot_dry_run.json` (committed, `kind: synthesized`) |
| Read-only NAT view | `get_value_by_xpath("Device/NAT/PortMappings")` or `saltrouter get` | the list parses into `PortMapping` with `uid`/`enable` present | `port_mappings_synthetic.json` (committed, `kind: synthesized`) |
| Read-only speed-test view | `get_value_by_xpath("Device/IP/Diagnostics/SpeedTest")` or `saltrouter diag speedtest-results` | the history columns have equal lengths under `zip(strict=True)` | `speed_test_results_synthetic.json` (committed, `kind: synthesized`) |
| Read-only logs | `get_logs()` or `saltrouter system logs` | the URI action returns a path; the second GET returns text | `logs_shape.json` (committed, `kind: synthesized`, redacted) |

The `--dry-run` reboot capture is safe because `run_write` returns before `client()` is called
(`cli.py:131-133`). It proves the action shape only; it does not prove the modem accepts a reboot.

### 5.5 Operator-only capture (the live reboot acceptance test)

**No agent — main session or subagent — may execute this test.** It is disruptive (the modem drops
the link) and it is the only test that proves the must-have "reboot the modem" path against real
hardware (`PINS.md:42-47`, `ARCHITECTURE.md:63`, `ADR-009`). It is an optional operator drill, not a
release gate: it records no release state, no tag waits on it, and it runs outside CI. The
daemon-facing half is the same acceptance through `scripts/operator/daemon-acceptance.sh`
(§6.7, `docs/runbooks/live-acceptance.md` §7); it too is unexecuted until every epic is complete and
the operator is onsite.

1. **Pre-state.** `get_device_info()` → record `up_time` and `reboot_count`; `get_wan_status()` →
   record `status`.
2. **Reboot.** The operator issues `client.reboot()` (the connector-only, non-idempotent path the
   daemon uses; `client.py:882-897`). The POST's connection drops; do not retry it.
3. **Poll.** `TcpStream::connect(modem.host:modem.port)` then `login()` until it succeeds, within
   ~5 minutes.
4. **Verify recovery.** `reboot_count` incremented (or `up_time` reset), WAN up, and an internet
   site GET succeeds.
5. **Record.** Capture the full pre/drop/recovery transcript, redacted. The operator also exercises
   the daemon's `POST /v1/reboot` once (`DESIGN.md:785-796`).

The operator wrapper `scripts/operator/reboot-acceptance.sh` implements steps 1–5 (step 2 is the
CLI's `sagemcom system reboot --yes`). Its `--help` and `--dry-run` invoke no client and
send nothing; they are the only agent-safe modes. The live mode requires `--i-am-the-operator` and
refuses `AGENT=1` or `CI=1`. No agent runs it.

The in-gate proof is `-P unit: api_reboot_action`, `-P unit: api_reboot_connector_only` and
`-P unit: api_reboot_post_send_io_not_resent`; the CLI mock tests
`test_cli_system_reboot_dry_run_matches_rt06_bytes_and_sends_nothing` and
`test_cli_system_reboot_with_yes_sends_one_reboot_action` exist from RE8 RT89, while the daemon
`control_reboot_requires_confirm` exists from RE12. The live proof is operator-run, not CI; no
`-P smoke` operator test exists yet. If the operator declines the disruptive reboot, the cutover is
blocked with an explicit `BLOCKING:` line (§7.3).

### 5.6 Synthesized fixtures (no oracle output)

The oracles have no fixture or test for `PortMapping`, `SpeedTestResult`, or the 61 CLI leaves that
only their source functions define (`models.py:132-190`; `source-inventory.md:53-54`, `162-163`;
`PARITY.md` §4.2–§4.3). These fixtures are therefore **synthesized**, not captured. They prove the
target parses a plausible shape; they do **not** prove the router sends that shape.

Two claims follow, and they are not the same:

- **API model rows** (`PortMapping`, `SpeedTestResult`, marked `kind: "synthesized"`) can never
  flip a row to `match` on their own; the regression test only proves the parse.
- **CLI read rows with no oracle output** (the 61 unpinned leaves) may flip to `match` when three
  things hold: the fixture is committed with `"oracle": false` and a `source` naming the oracle
  function and line, the named functional test asserts the projected field set, and the fixture was
  derived by reading that source function — not written from memory. `match` on such a row means
  "shape-port verified against the pin", never "byte capture". The ledger says which kind it is.

**`PortMapping` — `port_mappings_synthetic.json`.** A legacy reply envelope whose
`callbacks[0].parameters.value` is a list of mappings. Required fields `uid`, `enable`; include
`alias`, `status`, `externalInterface`, `externalPort`, `externalPortEndRange`, `internalInterface`,
`internalPort`, `protocol`, `service`, `internalClient`, `publicIp`, `description`, `creator`,
`target`, `leaseStart` to exercise the 19 fields (`models.py:135-153`). Do **not** add
`remoteHost` to the model: it is not a `PortMapping` field; the CLI reads it from the raw dict
(`cli.py:1137`). Source assertion: the target parses the list and preserves each field; no oracle
assertion is possible.

**`SpeedTestResult` — `speed_test_results_synthetic.json`.** The bare history object, with no
legacy envelope and no `SpeedTest`/`History` wrapper. Its keys are the comma-separated columns
`timestamp` (epoch ints), `selected_server_address`, `block_traffic`, `latency`, `upload` and
`download` (`client.py:914-923`). Include a `"false"` in `block_traffic` to exercise `RD-1`.
`SpeedTestResult.__post_init__` converts the timestamp with `time.localtime` and
`"%Y-%m-%d %H:%M:%S"` (`models.py:181-186`), so it is host-TZ dependent; the target asserts the
explicit-offset `format_timestamp(epoch, offset)` instead (`RD-3`). Source assertion: none; the
target regression test asserts the parse, the `RD-1` fix and the `RD-3` offset.

For `get_wan_status`, do **not** synthesize: the CLI `wan` command is a real secondary oracle with a
known projection (`cli.py:885-916`). Capture the live `IP_DATA` reply (agent-safe) and record it as
`live-readonly`.

### 5.7 Secret hygiene (hard rule)

- Use a rotated/test password for every capture. Never commit a real-credential `auth-key`,
  `pass_hash`, session id, nonce, or cookie.
- Choose a non-secret `getValue` target (`Device/DeviceInfo/ModelName`, `UpTime`, or a shape-only
  path); do not dump credential-bearing or Wi-Fi-secret paths.
- Redact every captured value that matches the oracle's `SECRET_KEY` (`output.py:8`); the fixture
  may keep the key with `"***"` so the redaction row has a fixture.
- Store any local credential file at mode 0600; never paste it into a transcript. Run `gitleaks` over the fixture
  directory before committing.
- The committed `login_success.json` uses the oracle's test session id `12345` and nonce
  `abcdef1234567890` (from `PT test_client_basic.py:243-244`); these are test values, not real
  credentials. Do not replace them with live values.

---

## 6. Daemon and control plane — self-spec cutover criterion

There is **no Python oracle** for `sagemcom-daemon` or its control plane. These are new behaviour,
not ports. They are therefore **not oracle rows** and do not count toward the 156 oracle rows. They
are a named self-spec cutover criterion: the daemon is cut over only when the table below is green,
the API dependency (`get_wan_status`) is green or explicitly excluded, and the operator has
installed the service on the target platforms.

The spec is `DESIGN.md` §10–§11 and `ARCHITECTURE.md` ADR-005/006/007/009. There is no
`file:line` oracle citation for these rows because no oracle file exists; the citation is the
design section that fixes the behaviour.

### 6.1 Config schema

`config.toml` is strict: every key is required, unknown keys and sections are rejected, and a
`schema_version` other than `1` is refused (`crates/sagemcom-config/src/load.rs`). The file is the
only source of a setting; `cli.toml`, `daemon.toml` and `.env` are gone and no environment variable
sets a setting. `modem.host`, `modem.user` and `modem.password` have no defaults; the shipped
template leaves them empty, and a command that validates the file exits 8 when one is empty. The
password is a file field, redacted in `config list`/`config get` and in `GET /v1/config`, and never
logged.

The 14 rows below are the gate rows that `crates/sagemcom-daemon/src/tests.rs::CONFIG_ROWS` checks.
The same `validate` pass also enforces `connection.timeout_secs`, `connection.min_request_interval_ms`,
the weekly `daemon.scheduled_reboot_weekday`/`_time` pair, `daemon.schedule_timezone`,
`daemon.stuck_modem_cooldown_secs`, `daemon.require_local_network_grant` and the `[logging]` range;
their `test_validate_*` tests live in `crates/sagemcom-config/src/validate/tests.rs` and do not add
gate rows.

| area | contract | spec citation | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|
| daemon | `daemon.interval_secs` int default `60`, validation `1..=86400` | `schema.rs::DaemonConfig`; `validate.rs`; `config.toml.example` | `schema.rs::DaemonConfig`; `validate.rs::validate_daemon` | `-P unit: test_validate_daemon_interval_below_min_is_rejected` | semantic | match | A value below one second or above one day fails fast at startup. |
| daemon | `daemon.probe_timeout_secs` int default `5`, validation `> 0` | `schema.rs`; `validate.rs` | `schema.rs::DaemonConfig`; `validate.rs::validate_daemon` | `-P unit: test_validate_probe_timeout_zero_is_rejected` | semantic | match | Governs the TCP probe and each site GET; zero is rejected before any probe runs. |
| daemon | `daemon.failure_threshold` int default `5`, validation `> 0` | `schema.rs`; `validate.rs` | `schema.rs::DaemonConfig`; `validate.rs::validate_daemon` | `-P unit: test_validate_failure_threshold_zero_is_rejected` | semantic | match | Consecutive failed cycles before a reboot; zero is rejected. |
| daemon | `daemon.reboot_cooldown_secs` int default `1800`, validation `>= 0` | `schema.rs`; `validate.rs` | `schema.rs::DaemonConfig`; `validate.rs::validate_daemon` | `-P unit: test_validate_reboot_cooldown_negative_is_rejected` | semantic | match | Zero is allowed (no cooldown); a negative value is rejected. |
| daemon | `daemon.max_reboots_per_run` int default `12`, validation `> 0` | `schema.rs`; `validate.rs` | `schema.rs::DaemonConfig`; `validate.rs::validate_daemon` | `-P unit: test_validate_max_reboots_zero_is_rejected` | semantic | match | In-memory rolling 24 h window; cleared on daemon restart, so the cap is per daemon run. |
| daemon | `daemon.scheduled_reboot_secs` int default `0`, validation `0..=2592000`; `0` disables the periodic reboot | `schema.rs`; `validate.rs` | `schema.rs::DaemonConfig`; `validate.rs::validate_daemon` | `-P unit: test_validate_scheduled_seconds_zero_is_accepted`; `-P unit: test_validate_scheduled_seconds_negative_is_rejected`; `-P unit: test_validate_scheduled_seconds_above_max_is_rejected`; `-P unit: test_validate_scheduled_seconds_max_is_accepted` | semantic | match | The timer is independent of the failure ladder; `0` is the off switch, and the maximum is thirty days. |
| daemon | `daemon.interface` string default `"auto"`; `"auto"` or an existing interface | `schema.rs`; `validate.rs` | `schema.rs::DaemonConfig`; `validate.rs::validate_interface` | `-P unit: test_validate_interface_auto_is_accepted` | semantic | match | `"auto"` picks the first matching interface by name for determinism; an unknown name is rejected before any probe runs. |
| daemon | `modem.host` string required, non-empty, no default | `schema.rs`; `validate.rs`; `template.rs` | `schema.rs::ModemConfig`; `validate.rs::validate_modem` | `-P unit: test_validate_default_config_names_the_host_key` | semantic | match | The template ships `host = ""`; a missing value fails validation with the `config set modem.host` fix. |
| daemon | `modem.port` int default `80`, validation `1..=65535` | `schema.rs`; `validate.rs` | `schema.rs::ModemConfig`; `validate.rs::validate_modem` | `-P unit: test_validate_port_zero_is_rejected` | semantic | match | Legacy `/cgi/json-req` port; zero and above-max values are rejected. |
| daemon | `modem.user` string required, non-empty, no default | `schema.rs`; `validate.rs`; `template.rs` | `schema.rs::ModemConfig`; `validate.rs::validate_modem` | `-P unit: test_validate_empty_user_names_the_user_key` | semantic | match | The template ships `user = ""`; an empty user fails validation with the key named. |
| daemon | `probes.sites` array default Google/Cloudflare/example, 1 to 16 absolute `http`/`https` URLs | `schema.rs`; `validate.rs`; `template.rs` | `schema.rs::ProbesConfig`; `validate.rs::validate_probes` | `-P unit: test_validate_probes_empty_list_is_rejected` | semantic | match | The site step fails only if **all** sites fail. Each site must be an absolute URL with a host; the full URL predicate table is in `validate/tests.rs`. |
| daemon | `control.socket_path` string, empty means the platform default; the parent must not let group or other users write it | `schema.rs`; `validate.rs`; `paths.rs` | `schema.rs::ControlConfig`; `validate.rs::validate_control` | `-P unit: test_validate_control_group_writable_socket_parent_is_rejected` | semantic | match | macOS `~/Library/Application Support/sagemcom/daemon.sock`; Linux `$XDG_RUNTIME_DIR/sagemcom-daemon.sock`, else `~/.local/state/sagemcom/daemon.sock`. A parent with group/other write access is rejected before any bind. |
| daemon | unknown sections and unknown keys are rejected | `load.rs`; `schema.rs` | `load.rs::parse` | `-P unit: test_load_unknown_daemon_field_names_the_section_field` | semantic | match | Every top-level section and every field is checked; a typo cannot be silently ignored. |
| daemon | `modem.password` string required, non-empty, no default; stored in the 0600 file, redacted on read, never logged | `schema.rs`; `validate.rs`; `template.rs`; `control.rs::config_view` | `schema.rs::ModemConfig`; `validate.rs::validate_modem` | `-P unit: test_validate_empty_password_names_the_password_key` | semantic | match | The template ships `password = ""`; `sagemcom config set modem.password --stdin` is the documented write path, and an empty value exits 8 with `--stdin` in the fix. |
| **Total** | **14 config rows** | — | — | — | — | **14 match / 0 unverified** | Config is validated before any probe. The gate table is `crates/sagemcom-daemon/src/tests.rs::CONFIG_ROWS`; every named test is in the `-P unit` profile and green. |

### 6.2 Ladder

One cycle runs every `interval_secs`, at most one at a time. The loop awaits each cycle inline and
polls the tick only between cycles, so a tick is coalesced, not queued (`DESIGN.md:192-202`). The
rules that must not drift are `DESIGN.md:599-610`. RE10 delivers the pure `decide` and the three
probes; RE11 delivers the loop that runs a cycle.

| area | contract | spec citation | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|
| daemon | Link gate: `!LOOPBACK && UP && (IPv4 not 169.254/16 or IPv6 not fe80::/10)`; link down **skips** the cycle | `DESIGN.md:646-658`, rule 1 `:601` | `probes.rs::link_up`; `probes.rs::local_link`; `ladder.rs::decide` | `-P unit: probes::tests::test_link_up_loopback_returns_false`; `-P unit: probes::tests::test_link_up_both_link_local_returns_false`; `-P unit: probes::tests::test_local_link_auto_picks_first_usable_returns_up`; `-P unit: probes::tests::test_local_link_explicit_loopback_returns_down`; `-P unit: probes::tests::test_local_link_explicit_link_local_only_returns_down`; `-P unit: ladder::tests::test_ladder_link_down_skips` | semantic | match | A local cable/Wi-Fi fault must never reboot. The predicate table covers loopback, both link-local families, a down interface, an explicit loopback/link-local interface and one usable record. The counter side of "leaves the counter unchanged" is the policy (§6.3, RE11); `decide` returns `Skip` and changes nothing. |
| daemon | Modem reachable: `TcpStream::connect(host:port)` with `probe_timeout_secs`; failure counts one failure and **short-circuits** steps 3–4 | `DESIGN.md:660-669`, rule 3 `:603` | `probes.rs::tcp_reachable`; `ladder.rs::decide` | `-P unit: ladder::tests::test_ladder_modem_down_short_circuit`; `-P integration: test_tcp_reachable_open_listener_returns_true`; `-P integration: test_tcp_reachable_closed_port_returns_false` | semantic | match | TCP only; no ICMP. The two cited tests use a loopback listener; the unroutable no-panic test dials TEST-NET-1 and proves only that a failed connect returns `false` without panicking. |
| daemon | WAN: `client.get_wan_status()` with the API 15 s timeout; `Down` or a transport error counts; `Unknown` does not count by itself and the site step still runs | `DESIGN.md:590-596`, rules 4–5 `:604-605` | `ladder.rs::decide` | `-P unit: ladder::tests::test_ladder_wan_down`; `-P unit: ladder::tests::test_ladder_wan_transport_error`; `-P unit: ladder::tests::test_ladder_wan_unknown_with_sites_ok_is_success`; `-P unit: ladder::tests::test_ladder_wan_unknown_with_sites_failed_is_failure`; `-P unit: state::tests::test_wan_step_unknown_path_is_unknown`; `-P unit: daemon::tests::daemon_unknown_wan_runs_the_site_step`; `-P unit: daemon::tests::daemon_unknown_path_runs_the_site_step` | semantic | match | Depends on the API `get_wan_status` row; the ladder takes the outcome as input and never calls the client. The client call and the status-string mapping are RE11/RT103: an unknown path or a REST-only firmware is `Unknown`, and the cycle still runs the site step. |
| daemon | Sites: HTTP GET each `probes.sites[]` concurrently with `probe_timeout_secs`; the step fails only if **all** fail; HTTP status < 400 is success | `DESIGN.md:660-669` | `probes.rs::sites_ok`; `ladder.rs::decide` | `-P unit: ladder::tests::test_ladder_sites_all_fail`; `-P unit: ladder::tests::test_ladder_sites_one_success`; `-P integration: test_sites_ok_one_success_among_failures_returns_true`; `-P integration: test_sites_ok_all_fail_returns_false`; `-P integration: test_sites_ok_captive_portal_200_returns_true`; `-P integration: test_sites_ok_server_error_returns_false` | semantic | match | A captive portal returning 200 passes the site step; the WAN step usually catches the fault. The integration tests use a loopback HTTP server. |
| daemon | At most **one** failure per cycle even if WAN and sites both fail; one outcome per cycle is the only state the decision produces | `DESIGN.md:599-610` | `ladder.rs::decide` | `-P unit: ladder::tests::test_ladder_one_failure_per_cycle`; `-P unit: ladder::tests::test_ladder_success`; `-P unit: ladder::tests::test_ladder_is_pure` | semantic | match | The ladder never acts and holds no counter; success-resets-counter and the reboot decision are the policy (§6.3, RE11). Cycle non-overlap is the loop's inline await (`DESIGN.md:192-202`) and is proven by RE11's `daemon_no_overlap`. |
| **Total** | **5 ladder rows** | — | — | — | — | **5 match / 0 unverified** | The ladder is a pure decision function plus two probes. RE10 (RT97–RT100) flipped all five rows on 2026-12-08: `decide` is clock-free, and the probes run against a loopback listener or a loopback HTTP server. |

### 6.3 Cooldown and cap

`Policy::decide(now, state, cfg)` is pure and takes `Instant` values from the caller
(`DESIGN.md:614-638`). Kani proves totality over the arithmetic.

| area | contract | spec citation | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|
| daemon | Threshold: `consecutive_failures >= failure_threshold` → reboot; reset the counter to 0; enter cooldown. A modem that still answers its TCP probe but whose API fails with `Connection`, `Timeout`, `LoginTimeout` or `Tls` is marked **stuck** instead (no reboot) while `daemon.stuck_modem_cooldown_secs > 0`; `0` keeps this ladder | `DESIGN.md:629-633`, rule 7 `:608`, §10.6 `:866-878` | `policy.rs::decide`; `policy.rs::Policy::record_reboot`; `state.rs::maybe_reboot`; `state.rs::Shared::mark_stuck` | `-P unit: policy_threshold_reboot`; `-P unit: daemon_reboot_after_threshold`; `-P functional: daemon_reboot_after_threshold`; `-P unit: state::tests::test_shared_api_failure_at_threshold_marks_stuck_without_reboot`; `-P unit: state::tests::test_shared_stuck_cooldown_zero_keeps_the_reboot_ladder` | semantic | match | Default 5 × 60 s ≈ 5 min of sustained failure. The actuator is mock-only; the call count is asserted, never executed. The stuck exception runs only behind a successful TCP probe and never calls the reboot actuator; the paused-clock daemon test proves the quarantine window. |
| daemon | Cooldown: `now < cooldown_until` → no reboot; failures are logged but not counted; cooldown does not extend | `DESIGN.md:632-635`, rule 8 `:609` | `policy.rs::decide`; `policy.rs::Policy::record_failure` | `-P unit: policy_cooldown_freeze`; `-P unit: test_policy_cooldown_not_extended`; `-P unit: test_policy_decide_returns_skipcooldown_at_threshold_while_cooling`; `-P functional: daemon_cooldown` | semantic | match | A successful probe does not clear the cooldown (`DESIGN.md:635-636`). A failure during the cooldown does not increment the counter. |
| daemon | Rolling cap: count reboots with `now - t < 24 h`; `>= max_reboots_per_run` → no reboot | `DESIGN.md:632-634`, rule 9 `:610` | `policy.rs::decide`; `policy.rs::Policy::prune` | `-P unit: policy_cap_refuses`; `-P unit: test_policy_cap_prunes_older_than_24h`; `-P functional: daemon_cap` | semantic | match | The 13th reboot in the daemon's lifetime window is refused; the in-memory window is cleared on restart, so the cap is per daemon run. |
| daemon | Scheduled: the periodic timer reboots on its own schedule, bypasses the threshold and cooldown, and is recorded in the rolling window and refused at the cap | `DESIGN.md:737-752`, rule 1 `:683-684` | `policy.rs::Policy::request_scheduled`; `state.rs::maybe_scheduled_reboot` | `-P unit: test_policy_scheduled_bypasses_cooldown`; `-P unit: test_policy_scheduled_at_cap_refused`; `-P unit: test_policy_scheduled_records_reboot_and_starts_cooldown`; `-P functional: daemon_scheduled_reboot`; `-P functional: daemon_scheduled_reboot_disabled`; `-P functional: daemon_scheduled_reboot_cap` | semantic | match | The timer bypasses the cooldown like a manual reboot but is recorded in the same 24 h window and bounded by `max_reboots_per_run`; the disabled test proves `0` is the off switch. The functional tests use the recording fake and a paused clock; no live reboot is issued. |
| daemon | Manual `POST /v1/reboot` ignores threshold and cooldown but is recorded in the rolling window and refused with 409 at the cap | `DESIGN.md:785-796` | `control.rs::reboot`; `policy.rs::request_manual` | `-P functional: control_reboot_cap`; `-P functional: control_reboot_one_call`; `-P unit: policy_manual_bypasses_threshold`; `-P unit: policy_manual_at_cap_refused`; `-P unit: control_reboot_cap`; `-P unit: control_reboot_one_call` | semantic | match | `confirm: true` is required and a cycle holding the lock is 409 `busy`; the attempt is recorded before the call, so a failed post-send reboot still starts the cooldown; a stray `curl` cannot reboot. Tests use a mock client; the live exercise is operator-only. |
| daemon | Kani: `decide` is total; a reboot is never returned while cooling down or at the cap | `DESIGN.md:1044-1046` | `policy.rs` | `-P unit: policy_totality`; Kani `kani_policy_decide_total`; `kani_policy_no_reboot_while_cooling_or_at_cap` | semantic | unverified | The harnesses are written in RE11; the nightly lane that runs them is RE15/RT123, so this row cannot be `match` yet. The counter is not bounded by the threshold: `record_failure` keeps incrementing while the cap suppresses a reboot (RE12 Phase 0 removed the false clause). |
| **Total** | **6 policy rows** | — | — | — | — | **5 match / 1 unverified** | The policy is the safety boundary; a false reboot is the worst failure. Row 6 waits on the RE15 Kani lane; the scheduled row is proven by the recording fake and a paused clock, and the manual row by the RE12 endpoint with a mock client. |

### 6.4 Control plane

`axum` JSON REST over a `tokio::net::UnixListener`; no TCP, no token, no TLS
(`DESIGN.md:707-717`). The socket is mode 0600; a stale socket is unlinked before bind and on clean
shutdown; peer uid is the boundary.

| area | contract | spec citation | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|
| daemon | UDS lifecycle: parent 0700, unlink stale, bind, chmod 0600, unlink on shutdown; no TCP listener; peer-uid 403 | `DESIGN.md:707-717` | `control.rs::bind`; `control.rs::serve`; `control.rs::PeerCred` | `-P functional: control_socket_lifecycle`; `-P unit: test_control_parent_mode_rejects_group_access`; `-P unit: test_control_stale_socket_is_unlinked`; `-P unit: test_control_live_socket_is_refused`; `-P functional: control_peer_mismatch_returns_forbidden`; `-P unit: test_peer_allowed_rejects_mismatch` | semantic | match | A live socket is never unlinked; the unlink guard compares `(dev, ino)` through `symlink_metadata`; a bind race says "occupied (possibly a second daemon)". |
| daemon | `GET /v1/status` → 200 status snapshot: uptime, last_check, consecutive_failures, last_reboot, reboots_last_24h, cooldown_remaining_secs, wan_state, version | `DESIGN.md:719-747` | `control.rs::get_status`; `state.rs::status_body` | `-P functional: control_status`; `-P unit: test_status_body_has_every_field`; `-P unit: test_status_body_before_a_check_has_null_check_and_reboot`; `-P unit: test_rfc3339_epoch`; `-P unit: test_rfc3339_leap_day`; `-P unit: test_rfc3339_known_instant`; `-P unit: test_rfc3339_clamps_before_epoch`; `-P unit: test_rfc3339_clamps_after_year_9999` | semantic | match | Timestamps are UTC RFC 3339 from a pure Hinnant formatter, clamped to 1970..9999; no `chrono`, no `time`. `last_check` is `null` before the first cycle. |
| daemon | `GET /v1/config` → 200 redacted view of all seven sections; `modem.password` is `***`; the view is built field by field so no path serializes the secret | `control.rs::config_view`; `schema.rs` | `control.rs::get_config`; `control.rs::config_view` | `-P functional: control_config_get`; `-P unit: control_config_get_redacts_the_password` | semantic | match | The view names `schema_version`, `[modem]` (including a redacted password), `[connection]`, `[output]`, `[daemon]`, `[probes]`, `[control]` and `[logging]`. |
| daemon | `POST /v1/reload` → re-read `config.toml`, parse and validate on the blocking pool, swap the live configuration, and return `{"config": …, "restart_required": [...]}`; a rejected reload leaves the running configuration untouched; the body is ignored and the daemon never writes the file | `control.rs::post_reload`; `config.rs::reload_config`; `config.rs::restart_required` | `control.rs::post_reload`; `config.rs::reload_config`; `config.rs::restart_required` | `-P functional: control_reload`; `-P functional: control_reload_then_get_shows_value`; `-P functional: control_reload_rejected_keeps_the_running_config` | semantic | match | The daemon has no write path: `sagemcom config set` writes the file and then calls this endpoint. `restart_required` names `modem.*`, `connection.*`, `control.socket_path` and `logging.*` changes, which are built at startup; every other change applies live. |
| daemon | `POST /v1/check` → run one cycle synchronously; 200 result; 409 when a cycle is already running or the modem is stuck; 502 on modem failure | `DESIGN.md:720-728`, `:192-202`, §11 stuck refusal | `control.rs::post_check`; `state.rs::run_cycle` | `-P functional: control_check_busy`; `-P functional: control_check_success_snapshot`; `-P functional: control_check_modem_failure_502`; `-P unit: control_check_busy`; `-P unit: control_check_modem_failure_502`; `-P unit: control_check_wan_failure_502`; `-P unit: control_check_failure_200`; `-P unit: control_check_success_snapshot`; `-P unit: control_check_manual_does_not_reboot`; `-P unit: control_check_next_cycle_reboots_after_manual_threshold`; `-P unit: control::tests::test_control_check_refused_while_stuck` | semantic | match | `try_lock`, no queue; a completed failing cycle is 200 `ok:false`; 502 only when the cycle aborts on the modem probe, a WAN transport error or a session error. A control-initiated check never actuates a reboot (it can move the counter); the scheduled loop decides. While the modem is stuck the endpoint is refused 409 `stuck` before any modem I/O. |
| daemon | `POST /v1/reboot` → requires `{"confirm": true}`; 202 accepted; 400 without confirm; 409 at cap or while stuck; 502 on modem failure | `DESIGN.md:785-796`, §11 stuck refusal | `control.rs::post_reboot` | `-P functional: control_reboot_requires_confirm`; `-P functional: control_reboot_cap`; `-P functional: control_reboot_one_call`; `-P functional: control_reboot_modem_failure_502`; `-P unit: control_reboot_requires_confirm`; `-P unit: control_reboot_cap`; `-P unit: control_reboot_one_call`; `-P unit: control_reboot_busy_409`; `-P unit: control_reboot_modem_failure_502`; `-P unit: control::tests::test_control_reboot_refused_while_stuck` | semantic | match | **Agent rule:** every test uses the recording fake; the fake records zero calls on 400/409 and exactly one on 202. While the modem is stuck the endpoint is refused 409 `stuck` before any modem I/O. The live exercise is operator-only. |
| daemon | `POST /v1/stop` → 200, then unlink the socket and exit 0 | `DESIGN.md:682-688`, `:720-728` | `control.rs::post_stop` | `-P functional: control_stop`; `-P unit: control_stop` | semantic | match | The same `watch` sender drives the loop and the server; the test reads the full 200 body before asserting the unlink. |
| daemon | Error body matches the CLI envelope: `{"error":{"type","message","field"?}}` | `DESIGN.md:729-734` | `control.rs::error_body` | `-P unit: control_error_body`; `-P unit: test_error_body_escapes_non_ascii` | semantic | match | Types `validation|busy|cap|stuck|modem|internal` (plus `forbidden` for the peer check); non-ASCII is escaped to lowercase `\uXXXX`, byte-asserted. |
| **Total** | **8 control rows** | — | — | — | — | **8 match / 0 unverified** | A real UDS in a temp dir is the proof; `curl --unix-socket` is the support tool. |

### 6.5 CLI daemon group (new surface)

These commands are **not** saltrouter parity. They talk to the control plane over the UDS and are a
self-spec surface (`DESIGN.md:828-837`).

| area | contract | spec citation | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|
| cli | `sagemcom daemon status` → `GET /v1/status` | `DESIGN.md` §11.2 | `commands.rs::run_daemon_status`; `daemon_client.rs::get` | `-P functional: cli_daemon_status` | semantic | match | The socket path is `control.socket_path` from the loaded `config.toml` when set, else the platform default. `--config` selects the file. |
| cli | `sagemcom daemon config show` → `GET /v1/config` | `DESIGN.md` §11.2 | `commands.rs::run_daemon_config_show`; `daemon_client.rs::get` | `-P functional: cli_daemon_config_show` | semantic | match | Redacted config; the password is `***`. |
| cli | `sagemcom daemon reload` → `POST /v1/reload`; prints the refreshed redacted config and the `restart_required` fields | `DESIGN.md` §11.2 | `commands.rs::run_daemon_reload`; `daemon_client.rs::post_empty` | `-P functional: test_daemon_reload_reports_restart_required` | semantic | match | The command sends an empty body; the daemon re-reads the file. A rejected reload surfaces the daemon's error and leaves the running configuration in place. |
| cli | `sagemcom daemon check-now` → `POST /v1/check`; 409 (busy or stuck) is surfaced, not retried | `DESIGN.md` §11.2 | `commands.rs::run_daemon_check_now`; `daemon_client.rs::post_empty` | `-P functional: cli_daemon_check_now` | semantic | match | The 409 body is surfaced with exit 4 and type `busy` or `stuck`; exactly one request (§12.3). |
| cli | `sagemcom daemon reboot --yes` → `POST /v1/reboot` with `confirm: true` | `DESIGN.md` §11.2 | `commands.rs::run_daemon_reboot`; `daemon_client.rs::post_json` | `-P functional: cli_daemon_reboot_confirm` | semantic | match | `[O]` live reboot is operator-only; the test uses a mock daemon. Without `--yes` the CLI exits 6 and sends nothing. |
| cli | `sagemcom daemon stop` → `POST /v1/stop` | `DESIGN.md` §11.2 | `commands.rs::run_daemon_stop`; `daemon_client.rs::post_empty` | `-P functional: cli_daemon_stop` | semantic | match | The daemon unlinks the socket; the CLI waits for it (5 s cap). |
| **Total** | **6 CLI rows** | — | — | — | — | **6 match / 0 unverified** | The CLI group is new surface, not an oracle row. |

### 6.6 Service subcommands

| area | contract | spec citation | rust_target | rust_tests | tier | status | rationale |
|---|---|---|---|---|---|---|---|
| daemon | `sagemcom-daemon install` renders the LaunchAgent plist or systemd unit, writes it, prints the enable command; never starts silently | `DESIGN.md` §10.8 | `service.rs::install` | `-P functional: daemon_install_render`; `-P unit: service::tests::daemon_templates_match_the_goldens` | semantic | match | Runtime templates under `packaging/*.in`; no `plist` crate, no `sd-notify`; the operator install is P2 (BLOCKING). The service is pointed at `config.toml`; the package no longer ships a per-user config and the operator creates it with `sagemcom config init`. |
| daemon | `sagemcom-daemon start` starts the installed service: `launchctl bootstrap` or `kickstart -k` on macOS, `systemctl --user daemon-reload` then `start` on Linux; refuses when the service file is absent | `DESIGN.md` §10.8 | `service.rs::start`; `cli.rs::run_start` | `-P unit: service::tests::test_service_start_macos_not_loaded_bootstraps`; `-P unit: service::tests::test_service_start_macos_loaded_kickstarts`; `-P unit: service::tests::test_service_start_linux_reloads_then_starts`; `-P unit: service::tests::test_service_start_macos_missing_plist_is_usage`; `-P unit: service::tests::test_service_start_linux_start_failure_names_loginctl`; `-P functional: test_daemon_start_after_install_runs_the_manager` | semantic | match | Mock runner, no real service manager; macOS chooses `bootstrap` versus `kickstart -k` from `launchctl print`; a missing file is exit 2 naming `install`; the Linux failure carries the `loginctl enable-linger` hint. |
| daemon | `sagemcom-daemon uninstall` stops the service and removes the unit/plist; leaves config and logs | `DESIGN.md` §10.8 | `service.rs::uninstall` | `-P functional: daemon_uninstall`; `-P unit: service::tests::service_uninstall_is_idempotent` | semantic | match | Mock runner; no real service manager in tests. |
| daemon | `sagemcom-daemon authorize` launches the installed app bundle once on macOS (`open -W -a <bundle> --args --authorize-local-network --config <path>`), accepts only a grant marker written within the last 120 s, and prints the System Settings path on a denial; Linux prints that no grant is needed and exits 0; a source build with no bundle reports that no bundle is installed | `DESIGN.md` §10.8 | `cli.rs::run_authorize`; `authorize.rs::subcommand`; `service.rs::resolve_bundle` | `-P unit: cli::tests::test_cli_parses_authorize_subcommand`; `-P unit: cli::tests::test_cli_authorize_granted_prints_success`; `-P unit: cli::tests::test_cli_authorize_denied_prints_the_settings_hint`; `-P unit: cli::tests::test_cli_authorize_on_linux_prints_not_required`; `-P unit: authorize::tests::test_authorize_subcommand_open_argv_is_exact`; `-P unit: authorize::tests::test_authorize_subcommand_with_a_stale_marker_is_denied`; `-P unit: authorize::tests::test_authorize_subcommand_without_a_bundle_reports_no_bundle`; `-P unit: service::tests::test_service_resolve_bundle_returns_the_app_ancestor` | semantic | match | `authorize` reuses the `open -W` runner that `start`/`uninstall` use; the bundle is resolved from the running binary, so an env override or a source build falls back without inventing a second seam. The marker only gates the CLI report — the daemon never reads it. |
| daemon | hidden `--authorize-local-network` mode starts no service and installs no logging; it loads and validates the config, creates the socket parent (0700) if missing, probes `modem.host:modem.port` every 2 s for up to 90 s, and writes `<control.socket_path parent>/local-network-grant` (0600, Unix timestamp) on the first success; exit 0 on success, 5 on timeout | `DESIGN.md` §10.8 | `authorize.rs::run`; `authorize.rs::run_with`; `cli.rs::Cli` | `-P unit: authorize::tests::test_authorize_run_with_success_writes_the_marker`; `-P unit: authorize::tests::test_authorize_run_with_timeout_returns_network_status`; `-P unit: authorize::tests::test_authorize_grant_is_fresh_rejects_an_old_marker`; `-P unit: authorize::tests::test_authorize_data_directory_is_the_socket_parent`; `-P unit: cli::tests::test_cli_parses_authorize_local_network_flag`; `-P unit: cli::tests::test_cli_authorize_flag_is_hidden_from_help` | semantic | match | This is the process macOS prompts; the flag is hidden because an operator never types it. The marker lives beside the control socket, so a custom `control.socket_path` moves it too. No live modem is touched in the unit tests (injected probe and clock). |
| **Total** | **5 service rows** | — | — | — | — | **5 match / 0 unverified** | `install`/`authorize`/`start`/`uninstall` are proven by the goldens and the mock-runner tests; the hidden authorize mode by the injected probe. `init` is no longer a daemon subcommand: the operator creates the file with `sagemcom config init`. The operator install is the separate §8 item 7. |

### 6.7 Daemon verification matrix and cutover criterion

No shadow or scaling tier is used. The daemon is verified by:

| Layer | Category | What it proves |
|---|---|---|
| Pure policy | `-P unit` | `decide` threshold/cooldown/cap, window pruning, manual cap, scheduled bypass/record/refusal, totality; no clock needed. The scheduled names are `test_policy_scheduled_bypasses_cooldown`, `test_policy_scheduled_at_cap_refused`, `test_policy_scheduled_records_reboot_and_starts_cooldown`. |
| Config | `-P unit` + `-P functional` | Schema, defaults, required-key rejection, unknown-key rejection, the one-file source, exit 8. |
| Ladder | `-P unit` | Link skip, modem short-circuit, WAN down/unknown, sites all-fail, one failure per cycle, status-string mapping. |
| Daemon loop | `-P unit` + `-P functional` | Paused time + recording fakes; no overlap; shutdown within the deadline; re-login without a count; the periodic timer fires, is disabled by `0`, and is capped; no live modem. The functional names are `daemon_no_reboot_on_link_down`, `daemon_reboot_after_threshold`, `daemon_cooldown`, `daemon_cap`, `daemon_no_overlap`, `daemon_shutdown_within_deadline`, `daemon_relogin_does_not_reset_threshold`, `daemon_scheduled_reboot`, `daemon_scheduled_reboot_disabled`, `daemon_scheduled_reboot_cap`. |
| Operator guard | `-P functional` | `daemon-acceptance.sh` refuses `AGENT=1`, refuses a missing operator flag, and `--dry-run` invokes nothing. |
| Control plane | `-P integration` | Real UDS, status/config/check/reboot/stop, permissions, stale-socket lifecycle. |
| CLI daemon group | `-P functional` | CLI ↔ daemon over the UDS; mock daemon for reboot; no TCP. |
| Service install | `-P functional` + operator smoke | Template rendering, install/start/uninstall wiring; operator install on macOS ARM and Linux. |
| Live reboot | `-P smoke` | Operator-only; never CI; never an agent (`PINS.md:42-47`). The daemon checklist is `scripts/operator/daemon-acceptance.sh` and stays unexecuted until every epic is complete and the operator is onsite. |

**Self-spec cutover criterion:** every row in §6.1–§6.6 is `match`, the `-P unit`/`-P functional`/
`-P integration` suites are green, the operator has installed the service on macOS ARM and Linux,
and the operator has recorded the live reboot acceptance transcript (§5.5). The daemon has no
oracle rows, so it does not change the oracle totals; it is a separate gate that must also be green.

---

## 7. Divergences, exclusions, and blocking contracts

### 7.1 Recorded divergences (RD)

| ID | Divergence | Source evidence | Why | Target regression test | Intended status |
|---|---|---|---|---|---|
| `RD-1` | `SpeedTestResult.block_traffic` parses `"false"` as `True` because `bool("false")` is truthy | `models.py:181-186`; `client.py:918` | Source defect. Fix it, do not freeze it (porting runbook §12). The target parses the string as a boolean. | `-P unit: model_speedtest_block_traffic_false` | `fixed` at cutover |
| `RD-2` | Session-cache file name uses keyed HMAC instead of `sha512(base_url&#124;user&#124;sha512(password))[:16]` | `sr_client.py:153-155`; `ARCHITECTURE.md:429-438` (`ADR-010`) | The oracle's name is a fast offline password verifier on disk. The change is non-user-observable; the cache survives restarts. | `-P unit: cache_key_hmac` | `fixed` at cutover |
| `RD-3` | `SpeedTestResult.timestamp` is rendered in the host's local time (`time.localtime`), so the same wire value formats differently by TZ | `models.py:181-186`; `client.py:918` | Host-TZ dependence is not portable and makes a byte claim impossible. The target formats with an explicit UTC offset: `format_timestamp(epoch, offset)`, no `chrono`. No wire byte changes. | `-P unit: model_speedtest_synthetic` | `fixed` at cutover |
| `RD-4` | The oracle's REST request retries `ServerDisconnectedError` for every call; the target refuses to resend a reboot after the request reached the wire | `client.py:368-402`; `client.py:241-251` | A reboot is not idempotent. A resend after a dropped connection may reboot the modem twice. Legacy and REST reboots both use `ConnectorOnly`; the `reboot` row stays `unverified` because no live reboot is executed. | `-P unit: api_reboot_rest`; `-P unit: api_reboot_connector_only` | `unverified` |
| `RD-5` | A missing `speed_test.history` returns a typed `ApiError::Protocol`, where the oracle raises an uncaught `KeyError` | `client.py:899-925` | A malformed reply must fail with a typed error, not a Python dictionary lookup. The wire reply is unchanged. | `-P unit: api_speedtest_missing_history` (`client/tests.rs:4716`) | `fixed` at cutover |
| `RD-6` | Legacy-only calls return `ApiError::NotSupportedInRest` under REST, where the oracle's `__ensure_legacy_api` raises `NotImplementedError` (and `run_speed_test`/`get_logs` post legacy unconditionally) | `client.py:587-592` | REST has no equivalent endpoint for these legacy actions; failing fast is the explicit contract, not a silent legacy POST. | `-P unit: api_speedtest_rest_is_not_supported`; `-P unit: api_speedtest_results_rest_is_not_supported`; `-P unit: api_logs_rest_is_not_supported`; `-P unit: api_wan_status_rest_is_not_supported`; `-P unit: rest_port_mappings_not_supported` | `unverified` at cutover (REST hardware absent, §7.3) |
| `RD-7` | `get_logs` rejects a non-origin-relative device URI, where the oracle concatenates the returned path blindly | `client.py:866-880`; `client.rs:1019,1645` | A device-supplied absolute URL would make the client GET a third-party origin with its session headers; the target accepts only an origin-relative path. | `-P unit: api_logs_rejects_absolute_uri` (`client/tests.rs:5067`) | `fixed` at cutover |
| `RD-8` | A batch reply whose `reply.actions` length differs from the sent batch returns a typed `Protocol` error, where the oracle's `zip` silently drops the missing positions | `sr_client.py:266-272`; `client.rs:1167` | A truncated reply must not make `get_many` return fewer keys than requested; positional outcomes are a contract. | `-P unit: request_short_reply_is_protocol` | `fixed` at cutover |
| `RD-9` | `paths` does not search the GUI `XPath` catalog: the command returns the typed `UnknownPath("catalog unavailable")` router error (exit 4) instead of `[{name,xpath}]` | `cli.py:296-317`; `source-inventory.md:98-100` | The 368,674-byte `gui_xpaths.json` is derived from firmware JavaScript and its licensing is unresolved, so the asset is not bundled (RT05 decision 2026-12-07). The row's contract narrows to the refusal. | `-P functional: test_cli_paths_catalog_unavailable_exit_four` | `fixed` at cutover |
| `RD-10` | A write preview redacts `parameters.value` when the action's `xpath` ends in `Password`, `KeyPassphrase`, `Passphrase`, `Secret` or `Key`, where key-suffix redaction alone misses a `setValue` secret | `cli.py:129-133` (`run_write` dry-run); `output.py:8-21` (key-suffix redaction) | Target hardening: `wifi set --password` and `ddns set --password` carry the secret under `parameters.value`, and the oracle's `--dry-run` prints it in cleartext. The redaction is the default; the `--show-secrets` opt-in bypasses it and reveals the previewed secret by design, like every other redacted surface. `system reboot --dry-run` stays byte-exact because its xpath has no secret. | `-P functional: test_cli_wifi_set_password_dry_run_redacts_the_key_passphrase`; `-P functional: test_cli_ddns_set_password_dry_run_redacts_the_password` | `fixed` at cutover |
| `RD-11` | Configuration is one `config.toml`, not the oracle's flags > environment > `.env` > `cli.toml` chain; no environment variable sets a setting, and only `--host`/`--user`/`--password` override for one run | `config.py:6`, `:9-25`, `:28-29`; `cli.py:236-261`; `crates/sagemcom-config/src/schema.rs`; `crates/sagemcom-cli/src/config.rs` | The 1.3.0 change rewrites `ADR-008` to one 0600 file as the only durable source, so the daemon and the CLI cannot disagree and a secret is not split across `.env` and the environment. A missing file, loose mode, unknown key, newer `schema_version` or empty required key exits 8. | `-P unit: test_config_resolve_uses_xdg_before_home`; `-P unit: test_config_resolve_user_and_password_flags_override`; `-P functional: test_cli_empty_config_password_exits_eight` | `fixed` at cutover |

`RD-1` is a source defect: `block_traffic` is a comma-separated string from the router
(`client.py:918`), so `bool("false")` is `True`. The target must parse `"true"/"false"` explicitly
and record the source defect. `RD-2` is a security deviation; no user-visible byte surface changes.
`RD-3` is a portability deviation: the rendered timestamp reflects the host TZ in the oracle and an
explicit offset in the target. `RD-4` is a safety deviation: the oracle retries any REST call on a
dropped connection, but a reboot may already have run, so the target sends it once. `RD-5` turns a
source crash into a typed error. `RD-6` makes the legacy-only REST refusal an explicit contract; it
stays `unverified` at cutover because no REST hardware exists (§7.3). `RD-7` is a security
deviation: the oracle concatenates a device-supplied URI onto the base URL, so an absolute URL would
send the request to another origin. `RD-8` is a robustness deviation: the oracle's `zip` silently
truncates a short reply, while the target refuses it so a positional outcome can never be invented.
`RD-9` is a scope deviation: the catalog asset is not bundled, so `paths` ports only its typed
refusal and never claims a search. `RD-10` is a target-hardening security deviation: the oracle's
write preview prints a new Wi-Fi passphrase or DDNS password in cleartext under
`parameters.value`, so the target redacts that value from the action's secret-suffixed xpath; no
other preview byte changes. The redaction is the default, not a hard block: `--show-secrets` bypasses
redaction everywhere, so it also reveals the previewed secret by design. `RD-11` is a deliberate
simplification: the oracle spreads a setting across flags, environment, `.env` and `cli.toml`, while
the target keeps one 0600 `config.toml` and three per-invocation overrides, so the two binaries read
exactly the same document and the password has one home.
The v1.4.0 release makes `human` the default presentation (`output.format = "human"`), adds
`output.color` (`auto`) and the twelve `[output.colors]` palette settings, and adds the global
`--color` per-run override. This is a target-only surface with no oracle counterpart; it changes no
oracle row or total and is recorded as a named exclusion in §7.2. The v1.4.0 modem-control commands
are target extensions listed in §4.7 and are likewise outside the 156-row oracle total.
A `fixed` row is not green until its regression test is in the gate.

### 7.2 Named exclusions

A surface absent from the matrix without an entry here reads as "forgotten" to a cutover audit.

| Surface | Status | Reason | Consequence |
|---|---|---|---|
| Daemon and control plane | Self-spec, not oracle rows | No Python oracle exists (`ARCHITECTURE.md:449`, `ADR-005`/`ADR-006`/`ADR-007`) | Verified by §6, not by oracle rows. |
| `pretty`, `tsv`, `raw` output | `semantic` by design | Python-specific indentation, key-union/cell rules, pass-through (`DESIGN.md:386-388`) | Byte parity is not claimed; shape/content is. |
| `human` output | Target-only default; named exclusion | The oracle has no human format; the per-command human views, ANSI palette, `output.format = "human"` default, `output.color = "auto"`, twelve `[output.colors]` roles and `--color` override are target extensions (`AGENTS.md`). | The oracle `-o json/pretty/jsonl/tsv/raw` rows stay unchanged; human output is not an oracle row and is asserted by the human functional tests. |
| `gui_xpaths.json` / `paths` | `fixed` row (`RD-9`), named exclusion | RT05 decision 2026-12-07: the 368,674-byte asset derived from firmware JS (`source-inventory.md:98-100`) is **not bundled**; licensing is unresolved. | `paths` exists and returns the typed `UnknownPath("catalog unavailable")` router error (exit 4, `DESIGN.md:908-910`); the target test is `test_cli_paths_catalog_unavailable_exit_four`; no catalog search is claimed. |
| REST `/api/v1` | `unverified`, not excluded | Full parity is locked (plan Decision 2); no REST hardware yet | A `BLOCKING:` line (§7.3) until hardware evidence or an explicit requirement amendment. |
| `get_wan_status` | `semantic` addition | No typed oracle method; secondary oracle `cli.py:880-917` | The daemon's WAN step depends on it; validate on the live box. |
| `WanStatus` | `semantic` addition | No oracle model; shape from `cli.py:892-916` and the committed live-readonly capture `wan_ip_data.json` | Same consequence as `get_wan_status`: probe-driven on the live box, no byte claim. |
| `get_logs` byte parity | `semantic` | Log text is timestamped/non-deterministic | A redacted shape fixture; no byte claim. |
| `commands` output | `semantic` | Click's tree is not cloned (`DESIGN.md:906-907`) | Lists every command; the structure is a Rust `clap` tree, not Click's. |

### 7.3 BLOCKING contracts

Each line names a contract that cannot be proven from the pinned source alone. A `BLOCKING:` line
is not a guess and not an invented fixture; it is a decision the plan owner must make.

- **`BLOCKING: REST /api/v1 parity has no hardware evidence.`** The oracle tests are mocked
  (`PT test_client_basic.py:693-959`); the cookie name is firmware-defined (`client.py:100-127`);
  no REST fixture is committed. Owner decision 2026-12-06: implement the REST and AUTO paths
  mock-only; no REST hardware exists. The rows stay `unverified`; this blocker no longer gates
  RE2.P2 but still prevents a `match` claim. Until then every REST row is `unverified`.
- **`BLOCKING: PortMapping has no oracle fixture or test.`** `models.py:132-167`;
  `source-inventory.md:53`. A synthesized fixture is `oracle: false` and cannot flip `match`.
  Decision: operator captures a read-only live reply, or the row becomes a named `semantic`
  exclusion with that reason. RE3 RT41/RT45 parse the synthesized rows but leave the row
  `unverified`.
- **Closed 2026-12-08 (RE3, `RD-1`/`RD-3`): `SpeedTestResult` has no oracle fixture or test.**
  `models.py:171-190`; `source-inventory.md:54`. The synthesized fixture cannot flip `match`; the row
  is recorded as `fixed` with `RD-1` (the `bool("false")` defect) and `RD-3` (the host-TZ
  timestamp), both with regression tests in the `-P unit` gate. An operator capture would be
  required only to claim `match`.
- **Closed 2026-12-06 (RE4): the `WanStatus` xpath set.** The leaf set is exactly `cli.py:892-916`:
  `Status`, `IfcName`, `LastChange`; `IPv4Addresses[]` (`IPAddress`, `SubnetMask`, `IPGateway`,
  `Dns`, `AddressingType`, `Status`); `IPv6Addresses[]` (`IPAddress`, `Origin`,
  `IPAddressStatus`); `IPv6Prefixes[]` (`Prefix`, `Origin`, `PrefixStatus`); and `Stats`
  (`BytesSent`, `BytesReceived`, `ErrorsSent`, `ErrorsReceived`, `DiscardPacketsSent`,
  `DiscardPacketsReceived`). The committed read-only capture
  `docs/captures/live-read-20261206T160458.txt:34` carries the matching `IP_DATA` reply, so every
  projected leaf exists. Unknown leaves stay `None`; no default is invented. No typed oracle
  method exists, so the row stays `unverified`.
- **Closed 2026-12-06 (RT04): byte float formatting.** The float corpus runs green over the captured
  fixtures; every float-bearing surface takes the `semantic` tier, so no `byte` row depends on
  Python's `float.__repr__` matching `serde_json`/`ryu` (`docs/spikes/04-floats.md:6`).
- **Closed 2026-12-07 (RT05): `gui_xpaths.json` provenance.** 368,674 bytes, 3,419 entries
  (`source-inventory.md:98-100`). Decision: do not bundle the asset; `paths` is a named exclusion
  (§7.2) and returns the typed "catalog unavailable" error (exit 4). The command still exists.
- **Closed 2026-12-06 (RT03): pyhumps acronym mapping.** `SNMP`, `CLID`,
  `gui_firmware_version`, `guiapi_version` are pinned by `docs/spikes/03-pyhumps.md:6`; the
  `#[serde(rename)]` fields and their tests are in `models.rs`/`models/tests.rs`.
- **`BLOCKING: the live reboot acceptance test has not been executed.`** The operator-only test
  (§5.5) is the only proof that the modem accepts a reboot and recovers. No agent may execute it
  (`PINS.md:42-47`, `AGENTS.md`). If the operator declines, this is the explicit cutover blocker.
- **`BLOCKING: operator install targets unavailable — the macOS ARM or Linux machine (or the
  operator) is missing.`** RE13.P2; the service install acceptance on both platforms has not run, so
  §8 item 7 is unmet. The rendered goldens are the agent-delivered proof.
- **`BLOCKING: the policy Kani row is unverified until the nightly lane runs.`** The two harnesses
  exist (`kani.rs`) and RE15 wires the weekly lane (`kani.yml`); the row flips only after a recorded
  green run. It is the only daemon row left `unverified`.
- **`BLOCKING: run_speed_test has no live test — the operator-only speed test blocks traffic and has
  not run.`** The row stays `unverified`; only the action shape is mocked (`RD-6`). An operator run,
  or a named exclusion, is required.
- **`BLOCKING: the legacy login/logout halves have no fake-modem test.`** `api_login_sha512` proves
  the SHA-512 shape and `api_logout_legacy` the session reset, but a fake-modem `logIn`/`logOut` test
  has not been written, so those halves stay `unverified`. The REST halves are covered by the REST
  blocker above.

### 7.4 OPEN items (affect specific rows, not the whole gate)

| Item | Affected rows | Decision |
|---|---|---|
| MD5/MD5_NONCE digest bytes are not asserted by a source test | `auth_md5`, `auth_md5_nonce` | The target test computes known vectors from `hashlib` and asserts them; no source edit. **Closed by RE2 RT28:** `test_auth_md5_known_vector` and `test_auth_md5_nonce_known_vector` carry the vectors in the `-P unit` gate, so both rows are `match`. |
| `get_encryption_method` probe on real firmware | `get_encryption_method` | Live SHA512 login is agent-safe; MD5/MD5_NONCE/REST need hardware. **Closed by RE2 RT31:** the probe order, lockout stop, no-match and AUTO→REST detection are pinned against mocked replies; the REST half stays under §7.3. |
| `commands` output structure | `commands` | Semantic port; the row never claims byte. |
| `time`/`usb` arbitrary payloads | `time`, `usb` | Semantic; a read-only capture gives shape, not byte. |
| `get_logs` text | `get_logs` | Semantic; redacted shape fixture. |
| 61 untested CLI leaves | §4.3 | Synthesized cases from the source command functions; `--dry-run` for writes, read-only for reads. **Closed by RE7/RE8:** every read leaf landed in RE7 and every write leaf has a `--dry-run`/action test in the `-P functional` gate. |
| Legacy HTTP 401 mapping | `transport status` (§3.3) | Legacy 401 maps to `Unknown`: every non-200 status except 400 and 404 (`vendor/python-sagemcom-api/sagemcom_api/client.py:254-266`). The RE0 sheet's earlier `Authentication` wording was wrong and is corrected. |
| Non-ASCII envelope escaping | `Legacy envelope` (§3.2) | The oracle's `json.dumps` uses the default `ensure_ascii=True` (`vendor/python-sagemcom-api/sagemcom_api/client.py:310`); `serde_json` emits raw UTF-8. The target does not emulate escaping because credentials and xpaths are ASCII in the supported surface; a decoded non-ASCII round-trip is proven instead. |
| `get_value_by_xpath` on a present callback without `parameters.value` | `get_value_by_xpath` | The target returns `Value::Null`; the oracle catches `KeyError` and returns `None` (`client.py:217-230`), so both read as absent rather than raising. |
| `get_many` has no default argument in Rust | `get_many` (§4.5) | Rust has no default arguments, so the signature does not gain an implicit `raise_on_error = false`; every caller passes `raise_on_error` explicitly (`false` at the CLI). The oracle's default is a call-site default, not a signature change. |

---

## 8. Cutover checklist

The gate is open only when **all** of the following are true. Anything else is `unverified` or
`mismatch` and blocks.

1. **Pin integrity.** `v1.6.0` = `3759c4c...`; saltrouter `2a1303c...`; both vendor trees clean;
   the §1.2 module hashes match.
2. **Fixture manifest.** `fixtures/python-sagemcom-api/manifest.json` exists and verifies all 90
   fixtures (per-fixture SHA-256/bytes/capture command/pin/kind), and `scripts/fixtures-verify.sh`
   passes offline.
3. **Oracle rows.** Every oracle row in §3–§4 (the target-only TLS row excepted) is `match` or a
   sanctioned `fixed`; zero `unverified`, zero `mismatch`. No row is parked "for later".
4. **Fixed rows.** Every `fixed` row has an `RD-n`, a divergence entry, a target regression test in
   the gate, and the source defect/decision recorded (the six fixed rows carry `RD-1`, `RD-2`,
   `RD-3`, `RD-5`, `RD-8`, `RD-9`, `RD-11`).
5. **Matrix completeness.** Every surface is a matrix or a named exclusion (§7.2); every matrix has
   a `Total` row; the CLI has all 70 leaves + 10 groups; the API has all 15 public methods.
6. **Byte conditions.** Every `byte` row proves §2.2 on its fixture, including a float and a
   non-ASCII string where applicable; no byte gate was silently downgraded.
7. **Daemon self-spec.** Every §6 row is `match`; `-P unit`/`-P functional`/`-P integration` green;
   the operator installed and started the service (`sagemcom-daemon start`) on macOS ARM and Linux.
8. **Live reboot.** The operator has recorded the §5.5 transcript (or `BLOCKING:` §7.3). The
   in-gate reboot tests are mocked; no agent executed a live reboot.
9. **No false green.** Every named test is in its gate (`-P unit` in CI, or the declared
   `-P functional`/`-P integration` local release gate), not `#[ignore]`d, filtered, feature-gated
   off, or excluded. A row flipped to `match` in a different PR from its test is a false green.
10. **No agent reboot.** Search the test suite and CI config for `reboot`; every occurrence is a
    mock or a `--dry-run` shape. The only live reboot path is the operator's §5.5 script.

### 8.1 Gate totals

| Matrix | Rows | `match` | `fixed` | `mismatch` | `unverified` |
|---|---:|---:|---:|---:|---:|
| API public methods | 15 | 7 | 1 | 0 | 7 |
| API auth/envelope/session/retry | 14 | 11 | 0 | 0 | 3 |
| API error map | 13 | 13 | 0 | 0 | 0 |
| API models | 5 | 2 | 1 | 0 | 2 |
| **API subtotal** | **47** | **33** | **2** | **0** | **12** |
| CLI groups | 10 | 10 | 0 | 0 | 0 |
| CLI top-level leaves | 23 | 22 | 1 | 0 | 0 |
| CLI group leaves | 47 | 46 | 0 | 0 | 1 |
| CLI output/exit/config/cache | 17 | 15 | 2 | 0 | 0 |
| CLI raw-action primitives | 12 | 11 | 1 | 0 | 0 |
| **CLI subtotal** | **109** | **104** | **4** | **0** | **1** |
| **Oracle total** | **156** | **137** | **6** | **0** | **13** |
| CLI target-only TLS row (§4.4; not an oracle row) | 1 | 1 | 0 | 0 | 0 |
| Daemon self-spec (§6) | 44 | 43 | 0 | 0 | 1 |
| **Grand total (as `parity-tests-verify.sh --check` counts it)** | **201** | **181** | **6** | **0** | **14** |

The oracle gate is **closed**: 137 of 156 rows are `match` and 6 are `fixed` (the sanctioned
`SpeedTestResult`, `get_speed_test_results`, `request(actions)` under `RD-8`, the session cache
under `RD-2`, `paths` under `RD-9` and the unified configuration under `RD-11`). RE7 promoted 43
rows — the ten groups, the 16 top-level read leaves and the 17 group read leaves — and RE8 promoted
37 more: the five §4.2 write leaves, 29 of the 30 §4.3 write leaves, the two §4.4 write gates and
the §4.5 `rpc` row. That leaves 13 oracle rows `unverified`: `system reboot` (mocked test only; the
live reboot is deferred until all epics are complete and the operator is onsite) + 12 API rows,
gated by the §7.3 REST, PortMapping, live-reboot and legacy login/logout blockers or named as §7.2
exclusions (`get_logs`, `get_wan_status`, `WanStatus`); `run_speed_test` is operator-only and blocked
in §7.3. `paths` counts among RE7's 43 but is `fixed`, not `match`, under `RD-9`; the configuration
row is `fixed` under `RD-11`.
The daemon self-spec gate is separate and green except the Kani row: RE10 delivered the 14 §6.1
config rows and the 5 §6.2 ladder rows, RE11 the policy rows it could prove (threshold, cooldown,
cap), RE12 the manual-reboot policy row and all eight §6.4 control rows, RE9 the six §6.5 CLI rows,
and RE13 the four service rows plus the hidden authorize mode. The 1.3.0 configuration change
rewrote §6.1 to the 14 keys the code validates, replaced §6.4 `PUT /v1/config` with
`POST /v1/reload`, and removed the `sagemcom-daemon init` row because the file is created by
`sagemcom config init`. The arithmetic: 156 = 137 + 6 + 0 + 13 for the oracle total, 109 = 104 + 4 +
0 + 1 for the CLI subtotal, and 44 = 43 + 0 + 0 + 1 for the daemon (14 config + 5 ladder + 6 policy
+ 8 control + 6 CLI + 5 service).
The script also parses the target-only config TLS row, which is not an oracle row, so the checked
total is 201 = 156 + 1 + 44; its 187 match/fixed is 181 `match` + 6 `fixed`, and its 14 unverified
is 13 + 1. The matrix is the contract the `/plan-run` epics must satisfy; it is not a claim that the
port is done.

---

*End of `PARITY.md`. Changes to a pin, a source behaviour, or a fixture require the re-capture
procedure in §5.3 and a re-baseline of the affected rows; never a silent bump.*
