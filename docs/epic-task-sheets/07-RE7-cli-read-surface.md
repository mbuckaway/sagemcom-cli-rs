# Epic task sheet — RE7 · CLI read surface (70-command read half)

| Field | Value |
|---|---|
| Epic | `RE7` |
| Phase(s) | `RE7.P1`, `RE7.P2`, `RE7.P3` |
| Milestone | `M4` |
| Size | L (13 tasks) |
| Owner role(s) | `tdd-rust-writer` |
| Status | `merged` |
| Topic branch | `topic/re7-cli-read-surface` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE7, §4 RE7, §4.0 (`RFR-41`–`RFR-59`, `RFR-51`–`RFR-52`); `PARITY.md` §4.1–§4.3; `DESIGN.md` §12.1, §12.5 |

## 1 Objective & outcome

An operator can read the modem's configuration across the read half of the 70-command surface: the
eleven overview/service reads, the group read leaves, and the five self-introspection/raw-read
commands. Every command returns the oracle row shape against the fake modem; no command sends a write
action.

Exact ownership: `crates/sagemcom-cli/src/commands.rs` read leaves (flat and grouped), `get`/`tree`/
`describe`/`commands`/`paths`, and the read-side test suites.

Non-goals: no write leaf (RE8), including `diag dhcp-servers` (`DhcpServerList`, RE8 RT86); no
`paths` catalog bundling until RT05's decision clears it, no duplicate WAN parse (must reuse
`get_wan_status`), no daemon command (RE9).

## 2 Prerequisites & entry criteria

- `RE6.P2` Exit and `RE3`/`RE4` methods green.
- `RE7.P3` entry: RT05's provenance decision recorded. If the catalog is not cleared, `paths` returns
  the typed "catalog unavailable" error and the exclusion is recorded; the command still exists.
- 61 of 70 leaves have no oracle test: every synthesized case cites its source function and uses a
  read-only capture or a committed/synthesized fixture; a hand-written guess is not a fixture.
- Scope guards: no write action is registered in this epic; no stub/placeholder command; no
  `pretty`/`tsv`/`raw` byte claim.

## 3 Task breakdown

### RT67 — `status` and `info` [PORT]

- **Build:** Compose the status summary (device, uptime, WAN, fiber, Wi-Fi, clients, CPU/memory) and
  `info [--processes]` (scalars plus memory/CPU/temperatures/processes) from typed/raw reads.
- **Dev-steps:**
  - Red: write both functional tests against the fake modem.
  - Green: implement the composition.
  - Refactor: one section builder per summary block; absent section omitted.
  - Validate: `--processes` is the only extra call.
- **Acceptance:** both commands produce oracle-shaped JSON against the fake modem; an absent section
  is omitted, not invented; `--processes` is the only extra call (`cli.py:515-589`).
- **RFR-trace:** `RFR-55` — rows `status`, `info` (§4.2).
- **Agent:** `tdd-rust-writer`.

### RT68 — `hosts` [PORT]

- **Build:** Return compact rows or raw host objects; active-only by default, `-a` for all; fields
  match the oracle's host row.
- **Dev-steps:**
  - Red: write active-filter, `--raw` and missing-name tests.
  - Green: implement the projection.
  - Refactor: reuse RT43's host mapper.
  - Validate: a host with a missing name still renders.
- **Acceptance:** active filtering and the field set are asserted; `--raw` returns full objects; a
  host with a missing name still renders (`cli.py:591-615`).
- **RFR-trace:** `RFR-56` — row `hosts` (§4.2).
- **Agent:** `tdd-rust-writer`.

### RT69 — `wan`, `fiber`, `lan` [PORT]

- **Build:** The WAN summary from `get_wan_status`, the fiber optical fields, and the LAN/DHCP-pool
  fields.
- **Dev-steps:**
  - Red: write one functional test per command.
  - Green: implement the three projections.
  - Refactor: `wan` calls the typed method, never a duplicate parse.
  - Validate: an absent optical module yields an empty object, not a panic.
- **Acceptance:** `wan` reuses the typed method; each command has a fake-modem test; an absent optical
  module yields an empty object, not a panic (`cli.py:880-999`).
- **RFR-trace:** `RFR-57` — rows `wan`, `fiber`, `lan` (§4.2).
- **Agent:** `tdd-rust-writer`.

### RT70 — `dns`, `time`, `voice`, `usb` and read `leds` [PORT]

- **Build:** The scalar/nested reads and the read form of `leds` (`{power_saving, mode}`).
- **Dev-steps:**
  - Red: one test per command, including `leds` without a mode.
  - Green: implement the reads.
  - Refactor: arbitrary nested payloads pass through without a schema.
  - Validate: `leds` without a mode sends no write action.
- **Acceptance:** each command has a test; `leds` without a mode sends no write action; an arbitrary
  nested payload passes through without a schema (`cli.py:1337-1493`).
- **RFR-trace:** `RFR-58`, `RFR-59` — rows `dns`, `time`, `voice`, `usb`, `leds` (§4.2).
- **Agent:** `tdd-rust-writer`.

### RT71 — `host` read leaves [PORT]

- **Build:** `host show IDENT`; resolve an ID as uid, MAC, IP, friendly name or host name, preferring
  active.
- **Dev-steps:**
  - Red: write the five-form resolution precedence test.
  - Green: implement the resolver and the leaf.
  - Refactor: one resolver shared by every group that accepts an IDENT.
  - Validate: a miss exits 7.
- **Acceptance:** resolution precedence is asserted for all five forms; a miss exits 7; `show`
  returns the full object (`cli.py:617-640`).
- **RFR-trace:** `RFR-41` — rows `host`, `host show` (§4.1, §4.3).
- **Agent:** `tdd-rust-writer`.

### RT72 — `wifi` read leaves [PORT]

- **Build:** `list`, `show`, `radios`, `clients`, `neighbors`; join SSID/AP/radio/security/channel/
  clients into rows; `clients -a` includes inactive.
- **Dev-steps:**
  - Red: one test per leaf, including the join fields.
  - Green: implement the joins.
  - Refactor: one row builder per leaf.
  - Validate: a missing radio is omitted.
- **Acceptance:** each leaf has a test; the join produces the oracle field names; a missing radio is
  omitted (`cli.py:709-880`).
- **RFR-trace:** `RFR-42` — rows `wifi`, `wifi list/show/radios/clients/neighbors`.
- **Agent:** `tdd-rust-writer`.

### RT73 — `dhcp` and `portfw` read leaves [PORT]

- **Build:** `dhcp leases [-a]`, `dhcp reservations`, `portfw list [-a]` over their aliases.
- **Dev-steps:**
  - Red: lease rows, reservation rows and port-map rows as failing tests.
  - Green: implement the reads.
  - Refactor: resolve the pool alias once.
  - Validate: inactive filtering is tested.
- **Acceptance:** lease rows and port-map rows match the oracle fields; inactive filtering is tested;
  the pool alias is resolved once (`cli.py:959-1143`).
- **RFR-trace:** `RFR-43`, `RFR-44` — rows `dhcp`, `portfw`, their read leaves.
- **Agent:** `tdd-rust-writer`.

### RT74 — `dmz`, `firewall`, `ddns`, `upnp` read leaves [PORT]

- **Build:** `dmz show`, `firewall show`, `ddns show`, `upnp show` with their documented shapes.
- **Dev-steps:**
  - Red: four shape tests.
  - Green: implement the reads.
  - Refactor: one field map per command.
  - Validate: no write is sent.
- **Acceptance:** four tests assert `{enabled,status,ip,mac}`, the firewall levels,
  `{clients[],services[]}` and `{enabled,igd,mappings[]}`; no write is sent (`cli.py:1237-1460`).
- **RFR-trace:** `RFR-45`, `RFR-46`, `RFR-47`, `RFR-48` — rows `dmz`, `firewall`, `ddns`, `upnp`
  and their `show` leaves.
- **Agent:** `tdd-rust-writer`.

### RT75 — `diag` read leaves and `system logs/accounts` [PORT]

- **Build:** `diag arp`, `diag speedtest-results` and `system logs/accounts`; `logs --save` writes
  the downloaded text. `diag dhcp-servers` is a write (`run_write([action("DhcpServerList", "Device",
  {})])`, `cli.py:1576-1581`), owned by RE8 RT86.
- **Dev-steps:**
  - Red: one test per leaf, including `--tail` and `--save`.
  - Green: implement the reads.
  - Refactor: reuse RT49's logs call.
  - Validate: `accounts` returns name/write/read-only lists.
- **Acceptance:** each returns the oracle shape; `logs --tail` limits rows; `accounts` returns
  name/write/read-only lists (`cli.py:1504-1681`).
- **RFR-trace:** `RFR-49`, `RFR-50` — rows `diag`, `system`, `system logs/accounts`.
- **Agent:** `tdd-rust-writer`.

### RT76 — `get`, `tree`, `describe` [PORT]

- **Build:** Scalar vs multi-value `get`, shape-only `tree -d N`, and `describe`
  (value/type/writable/kind/enum/min/max/pattern/default).
- **Dev-steps:**
  - Red: one test per command, including a multi-match predicate.
  - Green: implement the three.
  - Refactor: one xpath argument parser.
  - Validate: `tree` never dumps values.
- **Acceptance:** each has a test; a multi-match predicate returns a list; `tree` never dumps values
  (`cli.py:319-374`; `output.py:145-161`).
- **RFR-trace:** `RFR-52` — rows `get XPATH`, `tree XPATH`, `describe XPATH` (§4.2).
- **Agent:** `tdd-rust-writer`.

### RT77 — `commands` and `paths` [PORT]

- **Build:** Walk the clap tree for `commands`; search the catalog for `paths` with case-insensitive
  AND terms; if RT05 excludes the asset, return the typed "catalog unavailable" error.
- **Dev-steps:**
  - Red: write the commands walk test and the paths filter test.
  - Green: implement both; the exclusion path is a typed error.
  - Refactor: the catalog is loaded once, behind a seam.
  - Validate: the exclusion path exits non-zero without a panic.
- **Acceptance:** `commands` lists every registered node with args/options/help; `paths` filters
  correctly; the exclusion path is tested and exits non-zero without a panic (`cli.py:267-300`;
  `DESIGN.md` §12.5).
- **RFR-trace:** `RFR-51` — rows `commands`, `paths` (§4.2).
- **Agent:** `tdd-rust-writer`.

### RT78 — Top-level read parity suite [TEST]

- **Build:** Synthesize the missing cases for the 23 top-level leaves (the oracle tests only six) and
  run them against the fake modem.
- **Dev-steps:**
  - Red: enumerate every top-level read leaf as a failing test.
  - Green: wire fixtures per leaf.
  - Refactor: one fixture loader with a source-citation column.
  - Validate: every `[C]`-marked row uses a captured/synthesized fixture.
- **Acceptance:** every top-level read leaf in §4.2 has a named test; the `[C]`-marked rows use a
  captured/synthesized fixture, not a hand-written guess; no test is `#[ignore]`d.
- **RFR-trace:** `RFR-51`, `RFR-52`, `RFR-55`, `RFR-56`, `RFR-57`, `RFR-58`, `RFR-59`.
- **Agent:** `tdd-rust-writer`.

### RT79 — Group read parity suite [TEST]

- **Build:** Synthesize cases for every read leaf in §4.3 groups and assert the row shapes.
- **Dev-steps:**
  - Red: enumerate the ten group rows and their read leaves.
  - Green: wire the fixtures.
  - Refactor: no duplicated fixture across leaves.
  - Validate: no write leaf is executed.
- **Acceptance:** all 10 group rows and their read leaves have named tests; the suite records which
  rows remain semantic; no write leaf is executed.
- **RFR-trace:** `RFR-41`–`RFR-51` — the ten group rows and their read leaves.
- **Agent:** `tdd-rust-writer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-41` | RT71, RT79 | §4.1 `host`, §4.3 `host show` |
| `RFR-42` | RT72, RT79 | §4.1 `wifi`, its read leaves |
| `RFR-43` | RT73, RT79 | §4.1 `dhcp`, its read leaves |
| `RFR-44` | RT73, RT79 | §4.1 `portfw`, `portfw list` |
| `RFR-45` | RT74, RT79 | §4.1 `dmz`, `dmz show` |
| `RFR-46` | RT74, RT79 | §4.1 `firewall`, `firewall show` |
| `RFR-47` | RT74, RT79 | §4.1 `ddns`, `ddns show` |
| `RFR-48` | RT74, RT79 | §4.1 `upnp`, `upnp show` |
| `RFR-49` | RT75, RT79 | §4.1 `diag`, its read leaves |
| `RFR-50` | RT75, RT79 | §4.1 `system`, `system logs/accounts` |
| `RFR-51` | RT77, RT78 | §4.2 `commands`, `paths` |
| `RFR-52` | RT76, RT78 | §4.2 `get`, `tree`, `describe` |
| `RFR-55` | RT67, RT78 | §4.2 `status`, `info` |
| `RFR-56` | RT68, RT78 | §4.2 `hosts` |
| `RFR-57` | RT69, RT78 | §4.2 `wan`, `fiber`, `lan` |
| `RFR-58` | RT70, RT78 | §4.2 `dns`, `time`, `voice`, `usb` |
| `RFR-59` | RT70, RT78 | §4.2 `leds` (read) |

## 4 TDD protocol

Functional tests (`assert_cmd`) own every command's stdout shape and exit code. Unit tests own the
projections and the IDENT resolver. Integration tests own the fake-modem request/response.

Fixture sourcing: committed fixtures where the oracle has one; read-only captures (`live-readonly`)
for `[C]` rows; synthesized shapes for the 61 untested leaves, each labelled `oracle: false` and
citing its source function. A leaf with no fixture and no gate test blocks cutover.

Negative matrix: active/inactive filtering; missing name; absent optical module; a missing radio; a
lookup miss → 7; `paths` exclusion → typed error, no panic; `tree` never prints values; `leds`
read sends no write.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded. A read leaf with no test
is `BLOCKING:` for this epic's exit.

## 5 CI updates

No new workflow or context. The `unit` profile grows with every command test; `coverage` covers
`commands.rs`. `Gate success` remains the only required context.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for Click `expose_value=False`, `click.File`,
bool flag pairs and `Choice`.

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
- **Branch / PR / merge gate** — `topic/re7-cli-read-surface`, one PR, squash-merge, delete; required
  context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: output goes through the renderer only; `print_stdout` is not used in `commands.rs`.
Error types: a lookup miss returns the not-found typed error → exit 7. Async boundary: commands call
typed methods; no duplicate protocol code. Pin promotion: no new crate expected; the catalog seam is
`include_bytes!` only if RT05 clears it.

## 7 Validation required

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo nextest list -P unit --locked --message-format json > "${TMPDIR:-/tmp}/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/unit-list.json"
cargo nextest run -P unit --locked --no-fail-fast
cargo +nightly-2026-11-05 llvm-cov clean --workspace
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P unit --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P functional --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov report --branch --json \
  --output-path target/llvm-cov.json
jq -e '.data[0].totals.lines.percent >= 90 and .data[0].totals.branches.percent >= 90
  and .data[0].totals.branches.count > 0' target/llvm-cov.json
cargo deny --locked --config deny.toml check
cargo audit --locked
cargo machete
cargo hack check --rust-version --workspace --all-targets --locked
./scripts/fixtures-verify.sh
```

Epic-specific:

```sh
! rg -n 'unwrap\(|expect\(' crates/sagemcom-cli/src
! rg -n 'setValue|addChild|deleteChild|reinitialize' crates/sagemcom-cli/src/commands.rs
cargo build --workspace --locked
./target/debug/sagemcom paths __no_such_term__; test $? -ne 101
```

All must exit 0; the two `rg` checks must find no match; the `paths` invocation must not panic (a
Rust panic exits 101). It returns 0 with no rows when the catalog is bundled, or the typed "catalog
unavailable" error when RT05 excluded the asset. The `rg` check excludes `reboot` because help text
may name the future command; the write-action check covers `setValue`/`addChild`/`deleteChild`/
`reinitialize`.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT67–RT79 |

Sequential-writer rule: one writer inside `sagemcom-cli`. RT67 → RT70 (flat reads), RT71 → RT75
(groups), RT76 → RT77 (raw/self-introspection), RT78 → RT79 (suites). `commands.rs` is one compile
unit: no two tasks in parallel.

## 9 PR & merge

- Branch `topic/re7-cli-read-surface`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the leaf-to-test table for all 70 leaves (read leaves named, write
  leaves marked "not registered until RE8"); the fixture label per row; the `paths` decision; coverage
  and test count; every `OPEN:`.
- Green-check: `Gate success` only.
- A read row flips to `match` only with its named test in this PR; a synthesized row records its
  `oracle: false` label.

## 10 Deployment steps

No deployment. Artifacts land: flat reads (`commands.rs`), group reads, `get`/`tree`/`describe`/
`commands`/`paths`, the two parity suites.

## 11 Exit criteria

`RE7.P1` Exit:

- [x] The 11 leaves have named functional tests.
- [x] `wan` reuses `get_wan_status`.
- [x] No command sends a write action.

`RE7.P2` Exit:

- [x] Every read leaf in §4.3 has a test.
- [x] The host-resolution precedence test passes.
- [x] A write leaf is not registered until its RE8 task lands; no stub command exists.

`RE7.P3` Exit:

- [x] All five commands have tests.
- [x] If the catalog is not bundled, the exclusion is recorded in `PARITY.md` §7.2 and the command
      exits with a typed error, never a panic.

Status line: `2026-12-08 — RE7 merged as squash 66007db (PR #23); 836 unit / 112 functional / 1 doc test at the RE8 Phase 0 head; 98.01 % lines / 93.49 % branches at merge; 49 fixtures at merge.`

## 12 Open questions & risks

**Open questions**

- `Closed — paths catalog decision — RT05 assessed gui_xpaths.json (368,674 bytes, 3,419 entries) as not bundleable — evidence: PARITY.md §7.2, DESIGN.md §12.5.` Decision: do not bundle; `paths` is a named exclusion and returns the typed `UnknownPath("catalog unavailable")` router error (exit 4). The command exists and `test_cli_paths_catalog_unavailable_exit_four` pins it.
- `Closed — describe/tree defaults — DESIGN.md §12.5 required the numeric defaults before implementation; the inventory lists the commands but not the numeric defaults — evidence: cli.py:319-374, DESIGN.md §12.5.` Decision: transcribed from the pin — `tree` defaults to xpath `Device` and depth `1` (`cli.py:335-342`); `describe`'s field list is `xpath`, `value`, `type`, `writable`, `kind`, `enum`, `min-value`/`max-value`, `min-length`/`max-length`, `pattern`, `default` (`cli.py:344-374`). Both are cited by the functional tests.
- Scope — `diag dhcp-servers` is a write (`run_write([action("DhcpServerList", "Device", {})])`, `cli.py:1576-1581`), owned by RE8 RT86; it is not one of the 17 read leaves.

**Risks**

- `R-10` 61 untested leaves drift — mitigation: every synthesized case cites its source function and
  is reviewed; no fixture from memory.
- `R-3` catalog provenance blocks bundling — mitigation: typed error; named exclusion.
- `R-8` false green — mitigation: a row flips only with its green test here; every synthesized
  fixture carries `oracle: false`.
- `R-6` WanStatus leaks into `wan` — mitigation: RT69 calls the typed method; the unknown-leaf rule
  is RE4's.
