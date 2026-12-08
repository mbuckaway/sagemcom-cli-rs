# Epic task sheet — RE6 · CLI framework, output, config, cache and session commands

| Field | Value |
|---|---|
| Epic | `RE6` |
| Phase(s) | `RE6.P1`, `RE6.P2` |
| Milestone | `M4` |
| Size | M (7 tasks) |
| Owner role(s) | `tdd-rust-writer` |
| Status | `merged` |
| Topic branch | `topic/re6-cli-framework` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE6, §4 RE6, §4.0 (`RFR-31`–`RFR-38`, `RFR-54`); `PARITY.md` §4.2, §4.4; `DESIGN.md` §12 |

## 1 Objective & outcome

An operator can run `sagemcom` and get the oracle's JSON, errors and exit codes. This epic builds the
`clap` root with the ten groups and global flags, the four-layer config resolution, the output
pipeline (redact → filter → limit → project → render) with five formats, the stderr error envelope and
the 0–7 exit map, the XDG session cache with RD-2, and the `login`/`logout` commands.

Exact ownership: `crates/sagemcom-cli/src/{main,cli,config,output,exit,cache}.rs` and the
`login`/`logout` command handlers.

Non-goals: no read leaf beyond `get` (RE7), no write leaf (RE8), no daemon client (RE9), no cache for
the daemon (it never uses it).

## 2 Prerequisites & entry criteria

- `RE0.P1` Exit (walking-skeleton CLI root).
- `RE6.P2` entry: RT04's float decision recorded; it decides whether `json`/`jsonl` claims are
  `byte` or `semantic`.
- Scope guards: no password in help or a debug trace; no stub/placeholder command; no `chrono`; no
  `print_stdout` outside the renderer.

## 3 Task breakdown

### RT60 — clap root, groups and global flags [PORT]

- **Build:** Register the root, the 10 groups (`host` … `system`) and the global flags accepted before
  and after the subcommand; each read leaf is registered by its RE7 task, each write leaf by its RE8
  task.
- **Dev-steps:**
  - Red: write `assert_cmd` help tests for the root and each group.
  - Green: implement the root and the groups.
  - Refactor: one `global = true` definition per flag.
  - Validate: a flag placed after a subcommand parses.
- **Acceptance:** `sagemcom --help` and `sagemcom <group> --help` exit 0 for all 10 groups; a flag
  after a subcommand parses; no stub leaf exists and no command is invented (`cli.py:59-97`;
  `DESIGN.md` §12.1).
- **RFR-trace:** `RFR-38` — row `global flags` (§4.4).
- **Agent:** `tdd-rust-writer`.

### RT61 — Config resolution [PORT]

- **Build:** Flags > env (`SAGEMCOM_*`, then `SALTROUTER_*`) → `.env` (`--env-file`, `./.env`,
  `~/.config/sagemcom/.env`) → `cli.toml`, with the oracle defaults and no error for a missing
  config when flags supply the values.
- **Dev-steps:**
  - Red: write the pairwise precedence chain covering all four layers.
  - Green: implement the resolver.
  - Refactor: one precedence list, one loader per layer.
  - Validate: `.env` does not override a real env var.
- **Acceptance:** a pairwise precedence chain covering all four layers passes; `.env` does not
  override a real env var; `--password` is accepted but documented as exposed (`config.py:6,11-25`;
  `DESIGN.md` §12.6).
- **RFR-trace:** `RFR-36` — row `config` (§4.4).
- **Agent:** `tdd-rust-writer`.

### RT62 — Output pipeline [PORT]

- **Build:** Redact → filter → limit → project → render with five formats; the redaction regex and
  exempt sentinels; the filter operators and AND semantics; list-only limit; dotted-path projection.
- **Dev-steps:**
  - Red: write a stage-order test and one test per stage.
  - Green: implement the pipeline.
  - Refactor: each stage is a function over the same value type.
  - Validate: `--show-secrets` bypasses redaction only; an empty render writes nothing.
- **Acceptance:** a table test covers each stage and its order; `--show-secrets` bypasses only
  redaction; an empty render writes nothing (`output.py:8-21,95-161`; `DESIGN.md` §12.2).
- **RFR-trace:** `RFR-31`, `RFR-33`, `RFR-34` — rows `-o json`, `-o pretty`, `-o jsonl`, `-o tsv`,
  `-o raw`; `redaction`, `--show-secrets`; `filter`, `limit`, `project`.
- **Agent:** `tdd-rust-writer`.

### RT63 — Error envelope and exit codes [PORT]

- **Build:** Emit `{"error":{"type","message",…}}` compact and ASCII-escaped to stderr; map the error
  taxonomy to 3/4/5, clap to 2, confirmation to 6, not-found to 7.
- **Dev-steps:**
  - Red: write the mapping table test and the non-ASCII escape test.
  - Green: implement the envelope and the map.
  - Refactor: one function `ApiError → exit code`.
  - Validate: no command error maps to 1; an I/O failure exits 1.
- **Acceptance:** a table test asserts every mapping; a non-ASCII message is escaped on stderr; stdout
  stays UTF-8; no command error maps to 1, and an I/O failure exits 1 (`output.py:141-142`;
  `cli.py:37`; `DESIGN.md` §12.3).
- **RFR-trace:** `RFR-32`, `RFR-35` — rows `errors`, `exit codes` (§4.4).
- **Agent:** `tdd-rust-writer`.

### RT64 — Session cache [PORT]

- **Build:** XDG path, keyed-HMAC file name (RD-2), 32-byte key at 0600 created once, atomic write
  with mode 0600, delete on logout/auth error, no TTL and no locking.
- **Dev-steps:**
  - Red: write the 16-hex name, mode-0600 and re-read-after-restart tests.
  - Green: implement the cache.
  - Refactor: atomic write in one helper.
  - Validate: a missing key disables the cache with a warning, never fails the command.
- **Acceptance:** the cache test asserts the 16-hex name, mode 0600 and a re-read after restart; a
  missing key disables the cache with a warning, never fails the command; the daemon never reads it
  (`sr_client.py:118-182`; ADR-010).
- **RFR-trace:** `RFR-37` — row `session cache` (§4.4); `RD-2`.
- **Agent:** `tdd-rust-writer`.

### RT65 — Output/exit/config/cache parity suite [TEST]

- **Build:** Golden tests for all five formats, the stderr envelope, the four-layer config precedence,
  and the cache; include a non-ASCII value and a float from the RT04 corpus.
- **Dev-steps:**
  - Red: enumerate every §4.4 row as a failing test.
  - Green: wire the goldens.
  - Refactor: one fixture per format, one precedence fixture set.
  - Validate: no test depends on the host locale.
- **Acceptance:** every promoted §4.4 row (15) has a green test; the 2 RE8 rows stay unverified;
  byte claims are marked per RT04; no test depends on the host locale (`TZ` pinned).
- **RFR-trace:** `RFR-31`, `RFR-32`, `RFR-33`, `RFR-34`, `RFR-35`, `RFR-36`, `RFR-37` — all §4.4
  rows.
- **Agent:** `tdd-rust-writer`.

### RT66 — `login` and `logout` commands [PORT]

- **Build:** `login` → `{ok,host,user,session_id}` plus cache write, and `logout` → `{ok:true}` plus
  cache clear.
- **Dev-steps:**
  - Red: write both functional tests against the fake modem.
  - Green: implement the two commands.
  - Refactor: share the client construction with `get`.
  - Validate: a failed login exits 3 and writes no cache.
- **Acceptance:** both run against the fake modem; `login` output is byte-compared; a failed login
  exits 3 and writes no cache (`cli.py:468-484`).
- **RFR-trace:** `RFR-54` — rows `login`, `logout` (§4.2).
- **Agent:** `tdd-rust-writer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-31` | RT62, RT65 | §4.4 five formats |
| `RFR-32` | RT63, RT65 | §4.4 `errors` |
| `RFR-33` | RT62, RT65 | §4.4 `redaction`, `--show-secrets` |
| `RFR-34` | RT62, RT65 | §4.4 `filter`, `limit`, `project` |
| `RFR-35` | RT63, RT65 | §4.4 `exit codes` |
| `RFR-36` | RT61, RT65 | §4.4 `config` |
| `RFR-37` | RT64, RT65 | §4.4 `session cache` (RD-2) |
| `RFR-38` | RT60 | §4.4 `global flags` |
| `RFR-54` | RT66 | §4.2 `login`, `logout` |

## 4 TDD protocol

Functional tests (`assert_cmd`) own help, exit codes and stdout/stderr bytes. Unit tests own
redaction, filter/limit/project, the exit map and the cache name. No test talks to a live modem or a
live daemon; `login`/`logout` use the fake modem from RT14.

Fixture sourcing: goldens are generated from the oracle through the capture harness for the formats
the plan allows; `pretty`/`tsv`/`raw` are `semantic` by design (`PARITY.md` §7.2), so their tests
assert shape/content, never bytes. The cache test uses a temp XDG directory and asserts mode 0600.

Negative matrix: missing config with flags; `.env` not overriding env; `--show-secrets` scope; code 1
unwired; non-ASCII on both streams; failed login writes no cache; missing HMAC key warns and
continues; RD-2's keyed name.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded. Coverage includes the CLI
crate; a `main.rs`-only exclusion is the sole one.

## 5 CI updates

No new workflow or context. The `unit` profile grows; the CLI functional tests are `kind(test)` and run
under `-P functional` (the sheet's earlier "unit" wording was wrong; the local gate runs both
profiles). `Gate success` remains the single required context.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for Click global flags, `dict` order, compact
JSON and `chmod 0600`.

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
- **Branch / PR / merge gate** — `topic/re6-cli-framework`, one PR, squash-merge, delete; required
  context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: `print_stdout`/`print_stderr` are allowed only in `main.rs`/the renderer; use the
lint's `#[expect]` with a reason if needed. Error types: `anyhow` permitted in the binary at the
top-level only; typed errors inside modules. Async boundary: tokio current-thread runtime in
`main.rs`. Pin promotion: `clap`, `serde`, `hmac`, `sha2` exact-pinned; `chrono` is banned.

## 7 Validation required

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo nextest list -P unit --locked --message-format json > "${TMPDIR:-/tmp}/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/unit-list.json"
cargo nextest run -P unit --locked --no-fail-fast
cargo nextest run -P functional --locked --no-fail-fast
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
! rg -n '\.(unwrap|expect)\(' crates/sagemcom-cli/src crates/sagemcom-api/src --glob '!**/tests.rs'
! rg -n 'chrono' crates/sagemcom-cli/src
cargo nextest run -P unit -E 'test(cache_key_hmac)' --locked
```

All must exit 0; the two `rg` checks must find no match; `cache_key_hmac` is RD-2's regression test
named in `PARITY.md` §7.1 and must run by name.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT60–RT66 |

Sequential-writer rule: one writer inside `sagemcom-cli`. RT60 → RT61 → RT62 → RT63 → RT64 → RT65 →
RT66 is serial; RT65 assembles tests after the pieces are green.

## 9 PR & merge

- Branch `topic/re6-cli-framework`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the §4.4 row table with test names and tiers (RT04-based);
  the redaction and exit tables; the cache mode/key evidence; RD-2; coverage and test count; every
  `OPEN:`.
- Green-check: `Gate success` only.
- `pretty`/`tsv`/`raw` never claim byte; they stay `semantic`.

## 10 Deployment steps

No deployment. Artifacts land: root/groups (`cli.rs`), config (`config.rs`), output (`output.rs`),
exit (`exit.rs`), cache (`cache.rs`), `login`/`logout` handlers.

## 11 Exit criteria

`RE6.P1` Exit:

- [x] The pairwise precedence chain passes for all four layers.
- [x] `SALTROUTER_*` fallback is tested.
- [x] No password is printed in `--help` or a debug trace.

`RE6.P2` Exit:

- [x] Every promoted §4.4 row (15) has a green test; the 2 RE8 rows stay unverified.
- [x] A non-ASCII value is present in a byte test.
- [x] The cache test asserts mode 0600 and a 16-hex key.
- [x] RD-2 has its regression test.

Status line: `2026-12-08 — RE6 merged as squash 47acebf (PR #22); 619 unit / 47 functional / 1 doc test; 96.61 % lines / 93.37 % branches; 15 fixtures.`

## 12 Open questions & risks

**Open questions**

- `Closed — pretty/tsv/raw tier — PARITY.md §7.2 names them semantic by design, while the PROJECTPLAN
  §4.4 rows include them — evidence: PARITY.md §7.2, DESIGN.md §5.6.` Decision: they stay `semantic`
  for all three — the tests assert shape/content, never bytes, per `PARITY.md` §7.2.
- `Closed — cache key file path — DESIGN.md §12.7 names a key file in the cache directory, while the
  plan's RT64 did not name the path — evidence: DESIGN.md §12.7, ADR-010.` Decision: the key lives at
  `$XDG_CACHE_HOME/sagemcom/cache.key` (`~/.cache/sagemcom/cache.key` when the variable is unset).

**Risks**

- `R-11` secrets leak through argv/logs/cache — mitigation: `--password` documented as exposed; cache
  holds only session data; no secret in `Debug`.
- `R-5` float formatting breaks a `byte` claim — mitigation: RT65 marks claims per RT04.
- `R-8` false green — mitigation: every row flips only with its green test in this PR.
- `R-13` user-level service stops at logout — not this epic; RE13 documents it.
