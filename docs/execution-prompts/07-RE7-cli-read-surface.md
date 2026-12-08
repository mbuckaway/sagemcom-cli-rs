> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE7 · CLI read surface

You are the executing agent for epic **`RE7`** of `sagemcom-cli-rs`. You own the read half of the
70-command surface: eleven overview/service reads, every group read leaf, and `get`/`tree`/
`describe`/`commands`/`paths`. Why it matters: at M4 the operator can read the modem with the Rust
CLI; this is the value the port delivers before any write path exists.

This prompt is 1:1 with `docs/epic-task-sheets/07-RE7-cli-read-surface.md`: same `RT67`–`RT79`, same
`RFR-n` traces, same gate.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes; 90/90
line+branch non-zero never excluded; the pinned oracle is the only source of behaviour; no agent
reboots the modem.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §2.2, §3 `RE7`, §4 `RE7` (RT67–RT79), §4.0 (`RFR-41`–`RFR-59`), §5.1,
   §5.8.
3. `docs/ARCHITECTURE.md` — §6.2 (CLI), §7.3 (typed reads).
4. `docs/DESIGN.md` — §12.1 (command tree), §12.2 (pipeline), §12.5 (self-introspection), §5.2
   (WAN shape).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §2.2–§2.3, §4.1 (10 groups), §4.2 (23 top-level leaves), §4.3 (47 group
   leaves), §7.2 (named exclusions), §7.4 (61 untested leaves).
7. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §5, §11.
8. Source-oracle files:
   - `vendor/saltrouter-cli/src/saltrouter_cli/cli.py` (`:267-300` commands/paths, `:319-374`
     get/tree/describe, `:515-999` status/info/hosts/wan/fiber/lan, `:959-1236` dhcp/portfw,
     `:1237-1493` dmz/firewall/ddns/upnp/leds, `:1504-1681` diag/system)
   - `vendor/saltrouter-cli/src/saltrouter_cli/output.py` (`:145-161` tree/describe helpers)
   - `vendor/python-sagemcom-api/sagemcom_api/client.py` (typed reads the CLI calls)
9. Source-oracle tests:
   - `vendor/saltrouter-cli/tests/test_cli.py`
   - `vendor/saltrouter-cli/tests/conftest.py`
10. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
11. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

## Mission

Deliver, in order:

1. **RT67** — `status`, `info`. Trace `RFR-55`. Acceptance: oracle-shaped JSON; absent section
   omitted; `--processes` only extra call.
2. **RT68** — `hosts`. Trace `RFR-56`. Acceptance: active filter; `--raw`; missing name renders.
3. **RT69** — `wan`, `fiber`, `lan`. Trace `RFR-57`. Acceptance: `wan` reuses `get_wan_status`; each
   tested; absent optical module is an empty object.
4. **RT70** — `dns`, `time`, `voice`, `usb`, read `leds`. Traces `RFR-58`, `RFR-59`. Acceptance: each
   tested; `leds` read sends no write; arbitrary nested payload passes through.
5. **RT71** — `host show`. Trace `RFR-41`. Acceptance: five-form resolution; miss exits 7; full
   object on `show`.
6. **RT72** — `wifi` reads. Trace `RFR-42`. Acceptance: each leaf tested; join fields; missing radio
   omitted.
7. **RT73** — `dhcp`/`portfw` reads. Traces `RFR-43`, `RFR-44`. Acceptance: rows match; inactive
   filter; pool alias resolved once.
8. **RT74** — `dmz`/`firewall`/`ddns`/`upnp` reads. Traces `RFR-45`–`RFR-48`. Acceptance: four shapes
   asserted; no write sent.
9. **RT75** — `diag arp`/`speedtest-results` and `system logs/accounts` reads. Traces `RFR-49`,
   `RFR-50`. Acceptance: shapes; `--tail`; `--save`; accounts lists.
10. **RT76** — `get`/`tree`/`describe`. Trace `RFR-52`. Acceptance: multi-match list; `tree` never
    dumps values.
11. **RT77** — `commands`/`paths`. Trace `RFR-51`. Acceptance: every node listed; filters; typed
    catalog-unavailable error without panic.
12. **RT78** — top-level read parity suite. Traces `RFR-51`, `RFR-52`, `RFR-55`–`RFR-59`. Acceptance:
    every top-level read leaf named; `[C]` rows use a captured/synthesized fixture.
13. **RT79** — group read parity suite. Traces `RFR-41`–`RFR-51`. Acceptance: all 10 group rows and
    read leaves named; semantic rows recorded; no write executed.

**Epic exit.** `RE7.P1`: 11 leaves tested; `wan` reuses the typed method; no write action.
`RE7.P2`: every group read leaf tested; host resolution precedence; no write leaf or stub registered.
`RE7.P3`: five commands tested; if the catalog is excluded, the error is typed and recorded in
`PARITY.md` §7.2.

**Entry condition.** `RE6.P2` Exit and `RE3`/`RE4` methods green. For `RE7.P3`, verify RT05's
provenance decision; if missing, stop with `BLOCKING: gui_xpaths.json provenance unresolved — clear
the assessment or record the exclusion.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT67 → RT79 order; per task the failing test, files, acceptance
  command; the leaf-to-fixture table for all 70 leaves; the `paths` decision; the `OPEN:` list.
- **Topic branch:** `topic/re7-cli-read-surface`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** all `tdd-rust-writer`; `commands.rs` is one compile unit, so no two tasks in
  parallel.
- **Do not invent APIs.** Mirror the source command names, flags, aliases and row field names. The
  group names are `host`, `wifi`, `dhcp`, `portfw`, `dmz`, `firewall`, `ddns`, `upnp`, `diag`,
  `system`. Do not add a leaf the oracle does not have.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report. The
  catalog provenance is the carried blocker for P3.
- **Reboot rule:** no write action in this epic. `system logs` reads; it does not reboot. Do not
  register `system reboot`; that is RE8.P3 and operator-gated.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- Typed `thiserror` errors; a lookup miss is the not-found variant → exit 7.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
- Pin promotion: no new crate expected; the catalog seam is `include_bytes!` only if cleared.
- TDD placement/naming: functional (`assert_cmd`) per leaf; unit for projections/resolver. Names
  describe the leaf and the row key.
- Security: logs text is redacted; no secret is rendered; `--show-secrets` scope is RE6's.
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
- **Branch / PR / merge gate** — `topic/re7-cli-read-surface`, one PR per epic, squash-merge, delete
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

All must exit 0; the `rg` checks must find no match; the `paths` invocation must not panic (a Rust
panic exits 101). It returns 0 with no rows when the catalog is bundled, or the typed "catalog
unavailable" error when RT05 excluded the asset.

## Definition of done

- All 13 tasks done with acceptance demonstrated.
- Every read leaf in §4.2/§4.3 has a named test; every row flipped to `match` cites its fixture and
  test; synthesized rows carry `oracle: false`.
- `pretty`/`tsv`/`raw` stay `semantic` by the recorded exclusion.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- No write leaf registered; no stub command; no `BLOCKING:`/`todo!()`; every `OPEN:` closed.
- The `paths` decision is recorded in `PARITY.md` §7.2 if excluded.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (the IDENT resolver, the row
builders, the command tree, the catalog seam); parity evidence (leaf → test → fixture table, coverage,
count); `OPEN:` decisions; or the exact `BLOCKING:` line and the last green commit SHA.
