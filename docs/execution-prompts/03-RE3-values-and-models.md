> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE3 · Value reads and writes, models and typed reads

You are the executing agent for epic **`RE3`** of `sagemcom-cli-rs`. You own the four value methods
(xpath encoding, `str(value)` coercion, per-action suppression), the decamelize walker, the
`Device`/`DeviceInfo`/`PortMapping`/`SpeedTestResult` models (with RD-1), and the typed reads
`get_device_info`, `get_hosts`, `get_port_mappings` including their REST branches. Why it matters:
every CLI read and write in RE7/RE8 is a projection of these methods and models.

This prompt is 1:1 with `docs/epic-task-sheets/03-RE3-values-and-models.md`: same `RT35`–`RT45`, same
`RFR-n` traces, same gate. If they diverge, the sheet and the plan win.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes;
90/90 line+branch non-zero never excluded; the pinned oracle is the only source of behaviour; no
agent reboots the modem.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §1.4 (pyhumps, float, PortMapping/SpeedTest blockers), §2.2, §3 `RE3`,
   §4 `RE3` (RT35–RT45), §4.0 (`RFR-3`, `RFR-4`, `RFR-5`, `RFR-19`, `RFR-26`, `RFR-28`, `RFR-29`),
   §5.1.
3. `docs/ARCHITECTURE.md` — §6.1 (models), §7.3 (typed reads), §10.
4. `docs/DESIGN.md` — §5.1 (key normalisation), §5.2 (models), §5.3 (value ordering), §5.4
   (numbers), §5.6 (tiers), §9 (action primitive boundary).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §2.2–§2.3, §3.1 (`get_device_info`, `get_hosts`, `get_port_mappings`, the four
   value methods), §3.4 (all five model rows), §5.1 (committed fixtures), §5.6 (synthesized
   fixtures), §7.1 (RD-1), §7.3 (PortMapping/SpeedTest blocker).
7. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §5, §11.
8. Source-oracle files:
   - `vendor/python-sagemcom-api/sagemcom_api/client.py` (`:220-230` decamelize, `:642-726` value
     methods, `:743-752` device info, `:805-864` hosts/port mappings)
   - `vendor/python-sagemcom-api/sagemcom_api/models.py` (`:11-190`)
   - `vendor/python-sagemcom-api/sagemcom_api/action_error_exception_handler.py`
   - `vendor/saltrouter-cli/src/saltrouter_cli/cli.py` (`:1137` RemoteHost read, `:880-917` WAN
     projection)
9. Source-oracle tests:
   - `vendor/python-sagemcom-api/tests/unit/test_client_basic.py` (`:285`, `:997`, `:1015`, `:1056`,
     `:1083`, `:1108`, `:1172`, `:1255`)
   - `vendor/python-sagemcom-api/tests/conftest.py`
10. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
11. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

## Mission

Deliver, in order:

1. **RT35** — `get_value_by_xpath` with the oracle safe set. Trace `RFR-3`. Acceptance: every
   reserved byte encoded; `xpath_value` replays byte-for-byte; id 0.
2. **RT36** — `get_values_by_xpaths`. Traces `RFR-3`, `RFR-26`. Acceptance: mixed errors suppressed
   per action; ids in input order; the API takes an ordered slice of `(key, xpath)` pairs, so a
   length mismatch is unrepresentable.
3. **RT37** — `set_value_by_xpath`/`set_values_by_xpaths`. Trace `RFR-4`. Acceptance: `python_str`
   gives `True` → `"True"` and the exact int spelling; floats use the pinned `serde_json::Number`
   formatter and are checked against RT04 before any byte claim.
4. **RT38** — value-method suite. Traces `RFR-3`, `RFR-4`. Acceptance: every §3.1 value row has a
   named test; decoded `req` asserted; no live write.
5. **RT39** — decamelize walker. Trace `RFR-28`. Acceptance: property test never panics; every
   fixture key maps; the four acronyms are RT03's literal output.
6. **RT40** — `Device`/`DeviceInfo`. Trace `RFR-28`. Acceptance: both fixtures parse; unknown keys
   ignored; derived `id`/`name`; a missing `mac_address` stays `None` (required only on the fallback).
7. **RT41** — `PortMapping`/`SpeedTestResult`/RD-1/RD-3. Trace `RFR-29`. Acceptance: `"false"` →
   `false`; empty history `[]`; `RemoteHost` not a field; the timestamp is formatted with an explicit
   offset (RD-3); fixture `kind: "synthesized"`.
8. **RT42** — `get_device_info` with fallback. Trace `RFR-5`. Acceptance: fallback fixture parses;
   missing MAC fails; the aggregate path leaves the nested `software_version` untouched while the
   fallback decamelizes the top-level value (the tests assert different values,
   `client/tests.rs:1294,1377`); REST branch on the fake modem.
9. **RT43** — `get_hosts`/`get_port_mappings`. Trace `RFR-5`. Acceptance: hosts fixture parses;
   active filter; synthesized port map parses; missing `uid`/`enable` fails.
10. **RT44** — REST typed parsers. Traces `RFR-5`, `RFR-19`. Acceptance: explicit field maps;
    `/api/v1/home` then `/api/v1/hosts`; a 204 from `/api/v1/home` falls back to `/api/v1/hosts`,
    a 204 from `/api/v1/hosts` or `/api/v1/device` is `Unknown` (never an empty result); rows stay
    `unverified`.
11. **RT45** — model suite. Traces `RFR-28`, `RFR-29`, `RFR-5`. Acceptance: every §3.4 row has a
    named test; a renamed serde field fails; synthesized fixtures marked.

**Epic exit.** `RE3.P1`: four value rows in the gate; mixed-error suppression per action; no live
modem. `RE3.P2`: all §3.4 rows and the three typed-read rows have named tests; RD-1 and RD-3 green;
the fallback fails when MAC is absent.

**Entry condition.** `RE2.P2` Exit. For `RE3.P2`, verify `docs/spikes/03-pyhumps.md` exists with the
literal mapping. If it is missing, stop with `BLOCKING: pyhumps acronym mapping unverified — run the
RT03 probe or obtain the decision.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT35 → RT45 order; per task the failing test, files, acceptance
  command; the coercion table; the decamelize mapping table from RT03; the `OPEN:` list.
- **Topic branch:** `topic/re3-values-and-models`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** all `tdd-rust-writer`; serial inside `client.rs` and `models.rs`. Do not
  parallelize a value task with a model task.
- **Do not invent APIs.** Mirror the oracle names: `getValue`, `setValue`, `Device/DeviceInfo`,
  `Device/Hosts/Hosts`, `Device/NAT/PortMappings`, `capability-flags.interface`, `phys_address`,
  `user_host_name`, `host_name`, `speed_test.history`, `block_traffic`. Keep snake_case output names
  as pyhumps produces them.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report.
  The PortMapping/SpeedTest and pyhumps items are the carried blockers that bind this epic.
- **Reboot rule:** no reboot path here. Do not add `/device/reboot` or a `reboot` action; that is RE4
  and mock-only.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed `thiserror` errors for missing fields and length mismatch.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
  No `deny_unknown_fields` on the oracle models — unknown keys are dropped, as the oracle does.
- Pin promotion: `serde` with `preserve_order`; `indexmap` only if the plan already added it.
- Clocks: timestamps use the explicit-offset `format_timestamp(epoch, offset)` (RD-3); no `chrono`.
- TDD placement/naming: unit for encoding/coercion/decamelize/models and the REST parsers through
  the `Transport` seam; integration for the loopback socket flows.
  `model_speedtest_block_traffic_false` and `model_speedtest_synthetic` are the required RD-1 and
  RD-3 test names.
- Security: a model `Debug` does not print a secret-bearing field; fixtures carry no credential.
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
- **Branch / PR / merge gate** — `topic/re3-values-and-models`, one PR per epic, squash-merge, delete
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
! rg -n 'deny_unknown_fields' crates/sagemcom-api/src/models.rs
cargo nextest run -P unit -E 'test(model_speedtest_block_traffic_false) | test(model_speedtest_synthetic)' --locked
```

All must exit 0; both `rg` checks must find no match; the named RD-1 and RD-3 tests must run and
pass.

## Definition of done

- All 11 tasks done with acceptance demonstrated.
- `get_value_by_xpath`, `get_values_by_xpaths`, `set_value_by_xpath`, `set_values_by_xpaths`,
  `Device`, `DeviceInfo`, `get_device_info`, `get_hosts` are `match` with their named tests here.
  `get_port_mappings` and `PortMapping` remain `unverified` (no oracle fixture or test). Only
  `SpeedTestResult` is `fixed`, with RD-1 and RD-3 and the `kind: "synthesized"` label.
- `RD-1` and `RD-3` are recorded; `model_speedtest_block_traffic_false` and
  `model_speedtest_synthetic` are green in the gate.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- No `BLOCKING:` beyond the recorded model/REST contracts; no `todo!()`; every `OPEN:` closed with
  evidence.

## Finish

Hand back: branch + PR link; pinned toolchain; stable seams (`quote`, the coercion function, the
models, the typed reads); parity evidence (row keys + tests + fixtures + coverage + count); the
`kind: "synthesized"` labels; `OPEN:` decisions; or the exact `BLOCKING:` line and the last green commit.
