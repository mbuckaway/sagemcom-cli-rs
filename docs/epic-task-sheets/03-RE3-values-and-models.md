# Epic task sheet — RE3 · Value reads and writes, models and typed reads

| Field | Value |
|---|---|
| Epic | `RE3` |
| Phase(s) | `RE3.P1`, `RE3.P2` |
| Milestone | `M3` |
| Size | L (11 tasks) |
| Owner role(s) | `tdd-rust-writer` |
| Status | `merged` |
| Topic branch | `topic/re3-values-and-models` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE3, §4 RE3, §4.0 (`RFR-3`–`RFR-5`, `RFR-26`, `RFR-28`, `RFR-29`, `RFR-19`); `PARITY.md` §3.1, §3.4, §7.1; `DESIGN.md` §5, §9 |

## 1 Objective & outcome

An operator can read and write modem values as typed models: the four value methods with the oracle's
xpath encoding and `str(value)` coercion, the decamelize walker, `Device`/`DeviceInfo`/`PortMapping`/
`SpeedTestResult`, and the typed reads `get_device_info`, `get_hosts`, `get_port_mappings` including
their REST branches.

Exact ownership: `client.rs` value methods and typed reads, `models.rs`, the decamelize walker in
`models.rs`, and the REST typed parsers (device/home/hosts) added to the fake modem tests.

Non-goals: no reboot/speed-test action (the `SpeedTestResult` model is here; `run_speed_test` is
RE4), no WAN status (RE4), no CLI commands (RE7), no raw-action primitive (RE5).

## 2 Prerequisites & entry criteria

- `RE2.P2` Exit: auth matrix and AUTO green.
- `RE3.P2` entry: RT03's acronym mapping is pinned (`docs/spikes/03-pyhumps.md`); a field the probe
  could not settle is recorded as dropped.
- `PortMapping` and `SpeedTestResult` fixtures do not exist in the oracle: they are synthesized,
  labelled `kind: "synthesized"`, and cannot flip a row to `match` alone
  (`PARITY.md` §5.6).
- Scope guards: no `deny_unknown_fields` on the oracle models; no blanket camel→snake rewrite; no
  test writes to a live modem.

## 3 Task breakdown

### RT35 — `get_value_by_xpath` with encoding [PORT]

- **Build:** Send one `getValue` (id 0) with the xpath percent-encoded using the oracle safe set
  (`/=[]'@"` plus `_.-~`), decode the reply and unwrap the single-key shape.
- **Dev-steps:**
  - Red: write the reserved-byte encoding test and the `xpath_value` replay.
  - Green: implement the method and the encoder.
  - Refactor: one `quote` function used by every xpath surface.
  - Validate: the fixture replays byte-for-byte.
- **Acceptance:** the encoding test asserts every reserved byte; the value fixture replays
  byte-for-byte; a multi-match predicate is left to RT55's unwrap rule (`client.py:642,678`;
  `PT test_client_basic.py:285`).
- **RFR-trace:** `RFR-3` — row `get_value_by_xpath` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT36 — `get_values_by_xpaths` [PORT]

- **Build:** Emit one `getValue` per entry with ids in input-map order; suppress unknown-path errors
  per action; take an ordered slice of `(key, xpath)` pairs, so unequal lengths are
  unrepresentable (the oracle's `zip(strict=True)` is dead because both of its iterables have equal
  length).
- **Dev-steps:**
  - Red: write the mixed-error and the action-order tests.
  - Green: implement the multi-read.
  - Refactor: one action builder, one suppression predicate from RT21.
  - Validate: the good values survive the suppressed ones.
- **Acceptance:** a mixed-error fixture returns the good values and the suppressed ones; action ids
  follow insertion order (`client.py:664-686`).
- **RFR-trace:** `RFR-3`, `RFR-26` — rows `get_values_by_xpaths`, `ignore_unknown_paths`.
- **Agent:** `tdd-rust-writer`.

### RT37 — `set_value_by_xpath` and `set_values_by_xpaths` [PORT]

- **Build:** Emit `setValue` with `parameters.value` coerced by `python_str` for bool, null, int and
  string, and by the pinned `serde_json::Number` formatter for floats; one action per entry in input
  order.
- **Dev-steps:**
  - Red: write the coercion table test (`True` → `"True"`, `1.0` → `"1.0"`, int spelling).
  - Green: implement the writes.
  - Refactor: one coercion function (`python_str` for bool/null/int/string, the pinned
    `serde_json::Number` formatter for floats). The RT80 `parse_value` inverse is seeded later, not
    in RE3.
  - Validate: the float spelling is checked against RT04's corpus before any byte claim.
- **Acceptance:** a test asserts `True` → `"True"`, `1.0` → `"1.0"` and an int's exact spelling; the
  float spelling is checked against the RT04 corpus before claiming byte (`client.py:690-726`).
- **RFR-trace:** `RFR-4` — rows `set_value_by_xpath`, `set_values_by_xpaths` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT38 — Value-method suite [TEST]

- **Build:** Combine the four value methods with the committed xpath fixtures and a URL-encoding
  assertion; include a `--dry-run`-shaped request comparison.
- **Dev-steps:**
  - Red: name the suite; it fails before RT35–RT37 land.
  - Green: wire the four methods' tests.
  - Refactor: one fixture loader, no duplicated JSON.
  - Validate: every §3.1 value row has a named test.
- **Acceptance:** the suite is in the gate and asserts the decoded `req` value; every §3.1 value row
  has a named test; no test writes to a live modem.
- **RFR-trace:** `RFR-3`, `RFR-4` — rows `get_value_by_xpath`, `get_values_by_xpaths`,
  `set_value_by_xpath`, `set_values_by_xpaths`.
- **Agent:** `tdd-rust-writer`.

### RT39 — Decamelize walker [PORT]

- **Build:** The pure `CamelCase → snake_case` walker, keeping already-snake keys unchanged and
  stripping the whitespace from a key; pin the four acronym outputs from RT03. A whitespace-only
  key decamelizes to an empty string, so the walker does not promise a non-empty output.
- **Dev-steps:**
  - Red: write the property test and the fixture-key mapping test.
  - Green: implement the walker from RT03's literal output.
  - Refactor: no string allocation per unchanged key where avoidable.
  - Validate: Kani harness (`decamelize` never panics; only a whitespace-only key can empty) in the
    nightly lane; it is `#[cfg(kani)]` in `models/kani.rs`. `.github/workflows/kani.yml` does not
    exist yet and RE15 owns the lane.
- **Acceptance:** a property test never panics; a fixture test maps every key; the acronym test
  asserts the pinned names or records the dropped field (`client.py:220-230`; `DESIGN.md` §5.1).
- **RFR-trace:** `RFR-28` — rows `Device`, `DeviceInfo` (§3.4).
- **Agent:** `tdd-rust-writer`.

### RT40 — `Device` and `DeviceInfo` models [PORT]

- **Build:** Define the 37 fields as `Option<T>`, derive snake_case deserialization, compute
  `id = phys_address.upper()` and `name = user_host_name or host_name`, keep unknown keys ignored (no
  `deny_unknown_fields`).
- **Dev-steps:**
  - Red: write the two fixture parses and the unknown-key test.
  - Green: implement the models.
  - Refactor: derive the two computed fields in one place.
  - Validate: a missing `DeviceInfo.mac_address` deserializes as `None`, not a parse error.
- **Acceptance:** both fixtures parse; an unknown key does not fail; the derived fields are asserted;
  a missing `DeviceInfo.mac_address` deserializes as `None` (`models.py:74-127`).
- **RFR-trace:** `RFR-28` — rows `Device`, `DeviceInfo` (§3.4).
- **Agent:** `tdd-rust-writer`.

### RT41 — `PortMapping`, `SpeedTestResult`, RD-1 and RD-3 [PORT]

- **Build:** Define the models, parse the comma-separated speed-test history, format the timestamp
  with the explicit-offset `format_timestamp(epoch, offset)` (RD-3), and fix `block_traffic` to parse
  `"true"`/`"false"` explicitly.
- **Dev-steps:**
  - Red: write RD-1's regression test (`"false"` → `false`) first.
  - Green: implement the models and the explicit boolean parse.
  - Refactor: one history-column reader with equal-length validation.
  - Validate: an empty history is `[]`; `RemoteHost` is not a field.
- **Acceptance:** RD-1's regression test asserts `"false"` → `false`; an empty history is `[]`;
  `RemoteHost` is not a field; the timestamp is asserted against a non-UTC offset (RD-3); the
  fixture is labelled `kind: "synthesized"` (`models.py:132-190`; `RD-1`).
- **RFR-trace:** `RFR-29` — rows `PortMapping`, `SpeedTestResult` (§3.4).
- **Agent:** `tdd-rust-writer`.

### RT42 — `get_device_info` with per-leaf fallback [PORT]

- **Build:** Read the aggregate `Device/DeviceInfo`; on unknown aggregate, fetch leaves individually;
  require `mac_address` on the fallback path; support the REST `/api/v1/device` branch.
- **Dev-steps:**
  - Red: write the fallback fixture test and the missing-MAC failure test.
  - Green: implement the aggregate and fallback paths.
  - Refactor: both paths return a `DeviceInfo`; the aggregate path leaves the nested
    `software_version` untouched, the fallback decamelizes the top-level value.
  - Validate: the two paths assert different `software_version` values (`client/tests.rs:1294,1377`).
- **Acceptance:** the fallback fixture parses; a missing MAC fails on the fallback path; the aggregate
  path leaves the nested `software_version` untouched and the fallback decamelizes the top-level
  value, so the two tests assert different `software_version` values; REST is exercised with the fake
  modem (`client.py:743-752`; `PT test_client_basic.py:1108,1255`).
- **RFR-trace:** `RFR-5` — row `get_device_info` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT43 — `get_hosts` and `get_port_mappings` [PORT]

- **Build:** Parse `Device/Hosts/Hosts` including `capability-flags.interface`, apply active-only
  filtering, and parse `Device/NAT/PortMappings`.
- **Dev-steps:**
  - Red: write the hosts fixture parse, the active filter and the synthesized port-map parse.
  - Green: implement both reads.
  - Refactor: one host-row mapper shared with the CLI row in RE7.
  - Validate: a missing `uid`/`enable` fails.
- **Acceptance:** the hosts fixture parses; the active filter drops inactive rows; port mappings parse
  the synthesized fixture; a missing `uid`/`enable` fails (`client.py:805-864`;
  `models.py:132-167`).
- **RFR-trace:** `RFR-5` — rows `get_hosts`, `get_port_mappings` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT44 — REST typed parsers for device, home and hosts [PORT]

- **Build:** Map the REST payload fields explicitly (no decamelize); `/api/v1/home` then
  `/api/v1/hosts` fallback for hosts; a 204 from `/api/v1/home` falls back to `/api/v1/hosts`, while
  a 204 from `/api/v1/hosts` or `/api/v1/device` is `Unknown`, never an empty result
  (`client.py:384-386`).
- **Dev-steps:**
  - Red: one unit test per parser over the `Transport` seam.
  - Green: implement explicit field mapping.
  - Refactor: no blanket rename; a field map per payload.
  - Validate: the REST rows stay `unverified` until hardware evidence.
- **Acceptance:** each parser has a unit test over the `Transport` seam (a loopback fake modem is not
  used, as in RE2); field mapping is explicit; the REST rows stay `unverified` until hardware
  evidence (`client.py:743-752,805-819`).
- **RFR-trace:** `RFR-5`, `RFR-19` — rows `get_device_info`, `get_hosts`, `REST /api/v1`.
- **Agent:** `tdd-rust-writer`.

### RT45 — Model suite [TEST]

- **Build:** Golden-parse the committed fixtures, the synthesized PortMapping/SpeedTestResult
  fixtures, and the REST payloads; assert unknown-key drop, derived fields and required-field
  failures.
- **Dev-steps:**
  - Red: enumerate every §3.4 row as a failing test.
  - Green: wire the fixtures.
  - Refactor: one assertion helper for `Option` fields.
  - Validate: a renamed serde field fails the suite.
- **Acceptance:** every §3.4 row has a named test; the suite fails on a renamed serde field;
  synthesized fixtures carry `kind: "synthesized"` in the manifest.
- **RFR-trace:** `RFR-28`, `RFR-29`, `RFR-5` — rows `Device`, `DeviceInfo`, `PortMapping`,
  `SpeedTestResult`, `get_device_info`, `get_hosts`, `get_port_mappings`.
- **Agent:** `tdd-rust-writer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-3` | RT35, RT36, RT38 | §3.1 `get_value_by_xpath`, `get_values_by_xpaths` |
| `RFR-4` | RT37, RT38 | §3.1 `set_value_by_xpath`, `set_values_by_xpaths` |
| `RFR-5` | RT42, RT43, RT44, RT45 | §3.1 `get_device_info`, `get_hosts`, `get_port_mappings` |
| `RFR-19` | RT44 | §3.2 `REST /api/v1` (device/home/hosts) |
| `RFR-26` | RT36 | §3.3 `ignore_unknown_paths` |
| `RFR-28` | RT39, RT40, RT45 | §3.4 `Device`, `DeviceInfo` |
| `RFR-29` | RT41, RT45 | §3.4 `PortMapping`, `SpeedTestResult` |

## 4 TDD protocol

Unit tests own the encoding, coercion, decamelize, model parsing and the REST parsers through the
`Transport` seam; integration tests own the loopback socket flows. Golden fixtures:
`xpath_value.json`, `xpath_unknown_path_error.json`, `xpaths_mixed_errors.json`,
`device_info.json`, `device_info_fallback_partial.json`, `hosts.json`. Synthesized:
`port_mappings_synthetic.json`, `speed_test_results_synthetic.json`, both
`kind: "synthesized"`.

Negative matrix: every reserved byte; a multi-match predicate; an ordered pair slice (length
mismatch unrepresentable); a missing `uid`/`enable`; a missing `mac_address` on the fallback; unknown
keys dropped; empty history; `"false"` → `false` (RD-1); REST 204; REST 401/404.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded. Kani covers `decamelize`
in the nightly lane.

## 5 CI updates

No new workflow, no new required context. `unit` grows, because the REST parsers run through the
`Transport` seam; `integration` is unchanged. `coverage` covers `models.rs` and the value methods.
RD-1's regression test is in the `unit` profile and counts.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for `**kwargs` constructors, `humps.decamelize`,
`zip(strict=True)`, `isinstance` coercion and `bool("false")`.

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
  OpenSSL/system TLS. Local-time formatting uses the injected clock seam, not `chrono`.
- **Branch / PR / merge gate** — `topic/re3-values-and-models`, one PR, squash-merge, delete;
  required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: workspace lint table unchanged. Error types: typed missing-field and length-mismatch
errors. Async boundary: REST parsers consume the fake modem's payload; no new I/O seam. Pin
promotion: `serde`/`indexmap` only if not already present from RE0.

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
! rg -n 'deny_unknown_fields' crates/sagemcom-api/src/models.rs
cargo nextest run -P unit -E 'test(model_speedtest_block_traffic_false) | test(model_speedtest_synthetic)' --locked
```

All must exit 0; both `rg` checks must find no match. `model_speedtest_block_traffic_false` and
`model_speedtest_synthetic` are the RD-1 and RD-3 regression tests named in `PARITY.md` §7.1 and are
required by name.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT35–RT45 |

Sequential-writer rule: one writer inside `sagemcom-api`. RT35 → RT36 → RT37 → RT38 serial; RT39 →
RT40 → RT41 → RT42 → RT43 → RT44 → RT45 serial inside `models.rs`/`client.rs`. Do not run a value
task and a model task in parallel: both touch `client.rs`.

## 9 PR & merge

- Branch `topic/re3-values-and-models`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the four value rows with their tests; the model rows and the
  `kind: "synthesized"` labels; the RD-1 and RD-3 evidence; the REST rows' `unverified` status; coverage
  and test count; every `OPEN:`.
- Green-check: `Gate success` only.
- A model row fed by a synthesized fixture does not flip to `match` unless the plan's evidence rule
  is satisfied; record it as `unverified` otherwise.

## 10 Deployment steps

No deployment. Artifacts land: value methods (`client.rs`), decamelize and models (`models.rs`),
typed reads (`client.rs`), REST parsers (`client.rs`), the value and model suites.

## 11 Exit criteria

`RE3.P1` Exit:

- [x] The four value-method rows in `PARITY.md` §3.1 have in-gate tests.
- [x] Mixed-error suppression works per action.
- [x] No test uses a live modem.

`RE3.P2` Exit:

- [x] All §3.4 model rows and the three typed-read §3.1 rows have named tests.
- [x] RD-1 and RD-3 have their regression tests, green and in the gate.
- [x] The fallback test fails when the MAC is absent.

Status line: `2026-12-06 — RE3 merged (PR #18, squash a239490); unit 378 / integration 29; 97.00% lines / 92.15% branches; PortMapping and the REST rows unverified.`

## 12 Open questions & risks

**Open questions**

- **Closed 2026-12-06 — `SpeedTestResult` timestamp.** The oracle uses `time.localtime` and
  `"%Y-%m-%d %H:%M:%S"` (`models.py:181-186`), so its output is host-TZ dependent. The target uses
  `format_timestamp(epoch, offset)` with an explicit UTC offset and records `RD-3` (`PARITY.md`
  §7.1); see `DESIGN.md` §5.2.
- `OPEN: PortMapping "RemoteHost" — the oracle model does not carry it but the CLI reads it from the
  raw dict (PARITY.md §5.6, cli.py:1137) — options: keep it out of the model and expose the raw dict,
  or add a non-model accessor — evidence: PARITY.md §5.6.` Fallback: keep it out of the model; the
  CLI reads the raw reply.

**Risks**

- `R-4` pyhumps acronyms map unexpectedly — mitigation: RT39 uses RT03's literal output; dropped
  fields are recorded.
- `R-5` float formatting breaks a byte claim — mitigation: RT37 checks RT04's corpus before any byte
  claim; otherwise semantic.
- `R-6` WanStatus xpath set is incomplete — not this epic; RT45 must not pre-empt it.
- `R-2` REST parsers have no hardware — mitigation: explicit field maps, unit tests over the
  `Transport` seam, rows stay `unverified`.
- `R-8` false green — mitigation: synthesized fixtures never flip a row alone.
