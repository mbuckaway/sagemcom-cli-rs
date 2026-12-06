# Epic task sheet — RE0 · Walking skeleton and operator live-read baseline

| Field | Value |
|---|---|
| Epic | `RE0` |
| Phase(s) | `RE0.P0`, `RE0.P1`, `RE0.P2` |
| Milestone | `M0`, `M1` |
| Size | M (20 tasks) |
| Owner role(s) | Migration Lead; `tdd-rust-writer`; `config-writer`; `shell-code-writer`; operator |
| Status | `merged` |
| Topic branch | `topic/re0-walking-skeleton` |
| Plan refs | `PROJECTPLAN.md` §1.2, §2.1, §3 RE0, §4 RE0, §4.0, §5.1, §5.6, §7; `PARITY.md` §3.1–§3.2, §5.4; `DESIGN.md` §1–§3, §15.6; `ARCHITECTURE.md` §5, §7.1 |

## 1 Objective & outcome

A contributor can build the workspace, run the quality gate, and execute one read through the whole
stack: `sagemcom get Device/DeviceInfo/SerialNumber` against a fake modem on loopback. The real
`reqwest` transport sends a SHA512 legacy envelope; stdout is fixture-derived compact JSON plus one
newline; exit code is 0. The operator then proves the same read against the live modem with a
redacted transcript.

Exact ownership:

- workspace root `Cargo.toml`, `rust-toolchain.toml`, `rustfmt.toml`, `clippy.toml`, `deny.toml`,
  `.config/nextest.toml`, `.github/workflows/gate.yml`;
- `crates/sagemcom-api/src/{lib,transport,auth,client,session,errors}.rs` (minimal slices only);
- `crates/sagemcom-cli/src/{main,cli,config,output,exit}.rs` (root + `get` only);
- `crates/sagemcom-daemon/` manifest and stub `main.rs` only;
- `scripts/capture/live-read.sh`, `docs/spikes/*`, `README.md` build section.

Non-goals: no value writes, no models beyond the single-key reply, no CLI groups, no daemon
behaviour, no REST, no retry policy, **no reboot code path at all** — RT06 is a shape-only,
send-nothing probe and no probe opens a live modem.

## 2 Prerequisites & entry criteria

- `docs/` set complete (`PROJECTPLAN.md`, `ARCHITECTURE.md`, `DESIGN.md`, `PARITY.md`,
  `source-inventory.md`, `CI-AND-RELEASE.md`, `PINS.md`, `GROUND.md`), and the repo is
  documentation-only: `crates/` absent, `git status --porcelain` clean.
- Both vendor trees present at the pins and clean:
  `git -C vendor/python-sagemcom-api describe --tags --exact-match` = `v1.6.0`;
  `git -C vendor/python-sagemcom-api rev-parse HEAD` = `3759c4c7c9d17a7d104587655f59173128aa16d1`;
  `git -C vendor/saltrouter-cli rev-parse HEAD` = `2a1303c0e5c1b9fd779a87623be5ab954aae6255`;
  `git -C vendor/python-sagemcom-api status --porcelain` and the saltrouter equivalent are empty.
- `fixtures/python-sagemcom-api/` holds the 11 committed fixtures; `fixtures/python-sagemcom-api/manifest.json`
  does not exist yet (RT07 drafts it, RT118 finalizes).
- Host toolchain recorded: rustc/cargo 1.100.1, Python 3.15.2, `uv`, `gh`, `jq` (`GROUND.md`).
- `RE0.P1` entry: `RE0.P0` Exit; RT01 `PASS`; RT02, RT03 and RT04 results available (RT03 does not
  block digests; RT04 decides the float tier).
- `RE0.P2` entry: `RE0.P1` Exit **and** the operator-availability `BLOCKING:` resolved — a reachable
  modem, a rotated test password, and a non-secret `getValue` target agreed.

Scope guards: this epic must not touch `models.rs` beyond what RT13 needs, must not register any
write command, must not create a REST path, and must not run anything against a non-loopback address
in tests or probes.

## 3 Task breakdown

### RT01 — Spike: edition-2024 workspace and MSRV [TEST]

- **Build:** A throwaway virtual workspace with three empty crates proving `cargo build`,
  `cargo fmt --check` and `cargo clippy -- -D warnings` on rustc 1.100.1 with `edition = "2024"`,
  `resolver = "3"`, `rust-version = "1.88"`; committed result `docs/spikes/01-toolchain.md`; the
  throwaway tree is deleted.
- **Dev-steps:**
  - Red: write the probe record's command/expected-exit table before running anything.
  - Green: run each command in the throwaway tree; paste literal `rustc -V` output and each exit code.
  - Refactor: none (probe artifact); delete the throwaway tree.
  - Validate: `cargo hack check --rust-version --workspace --all-targets` in the throwaway tree;
    record the MSRV accepted.
- **Acceptance:** the record contains `rustc -V`, every command's exit code, and the `cargo hack`
  MSRV result; the throwaway tree is absent from `git status`; `docs/spikes/01-toolchain.md` is the
  only new path.
- **RFR-trace:** `RFR-0` — no parity row (enablement; §4.0).
- **Agent:** `tdd-rust-writer`.

### RT02 — Spike: `axum` over `UnixListener` [TEST]

- **Build:** A minimal `axum` 0.8 router serving `GET /v1/status` over `tokio::net::UnixListener` in
  a test; if `axum::serve` does not accept the listener, prove the short `hyper` `http1` accept loop
  instead. Result in `docs/spikes/02-axum-uds.md`.
- **Dev-steps:**
  - Red: write the failing serve-and-fetch test first.
  - Green: make the chosen shape serve one request over a temp-dir socket.
  - Refactor: keep the smallest shape that compiles; record the exact crate versions.
  - Validate: run the test under `cargo nextest`; record whether socket mode 0600 can be set before
    the first accept.
- **Acceptance:** the record names which shape compiled and ran, the exact dependency versions, and
  the mode-0600 answer (`DESIGN.md` §11.1, Q6); no TCP port is opened.
- **RFR-trace:** `RFR-69` — no parity row; daemon self-spec §6.4.
- **Agent:** `tdd-rust-writer`.

### RT03 — Spike: pyhumps acronym mapping [TEST]

- **Build:** Run the pinned oracle's `humps.decamelize` on `SNMP`, `CLID`, `gui_firmware_version`,
  `guiapi_version` and the 37 `Device`/`DeviceInfo` fixture keys; print the literal outputs into
  `docs/spikes/03-pyhumps.md`.
- **Dev-steps:**
  - Red: list the exact keys to probe in the record before running.
  - Green: `uv run --project /tmp/oracle-api python -c "import humps; ..."` from an isolated
    worktree; paste the literal output.
  - Refactor: turn the output into the serde rename list for RT39/RT40.
  - Validate: re-run the command; the output is byte-identical.
- **Acceptance:** the probe file records the command and literal output; the serde rename list is
  fixed from that output, not memory (`source-inventory.md:55-57`); a field the probe cannot settle
  is recorded as dropped with the reason.
- **RFR-trace:** `RFR-28` — rows `Device`, `DeviceInfo` (§3.4).
- **Agent:** `python-code-writer`.

### RT04 — Spike: float-formatting corpus [TEST]

- **Build:** Emit the same float values through Python `json.dumps(..., separators=(",",":"))` and
  Rust `serde_json` with `preserve_order`, including `1e20`, `1.0`, `-0.0` and a long mantissa;
  record the differing spellings in `docs/spikes/04-floats.md`.
- **Dev-steps:**
  - Red: write the corpus table with an expected spelling per value per stream.
  - Green: run both serializers; paste the literal bytes.
  - Refactor: classify each surface (`stdout compact`, `jsonl`, `stderr`, legacy `req`) as `byte`
    or `semantic`.
  - Validate: no `byte` claim survives without a matching corpus row.
- **Acceptance:** every surface is named and classified; each failing condition is stated
  (`PARITY.md` §2.2); the record is committed under `docs/spikes/04-floats.md`.
- **RFR-trace:** `RFR-31` — rows `-o json`, `-o jsonl`, `errors` (§4.4); feeds the byte gate.
- **Agent:** `tdd-rust-writer`.

### RT05 — Spike: `gui_xpaths.json` provenance [DOC]

- **Build:** Read the pinned asset (`vendor/saltrouter-cli/src/saltrouter_cli/data/gui_xpaths.json`,
  368,674 bytes, 3,419 entries) and the saltrouter repository metadata; record origin, licence
  signals, and the two options (bundle with `include_bytes!`, or named exclusion with a typed
  "catalog unavailable" error) in `docs/spikes/05-xpaths-provenance.md`.
- **Dev-steps:**
  - Red: write the evidence checklist (origin, licence, derivation) before reading.
  - Green: cite the file:line evidence for each checklist item.
  - Refactor: state one recommendation and its consequence for RT77.
  - Validate: the doc names the asset path and size it actually observed.
- **Acceptance:** the record states the evidence and a recommendation; if unresolved it opens the
  exact `BLOCKING:` with the decision needed (`source-inventory.md:98-100`, `DESIGN.md` §12.5).
- **RFR-trace:** `RFR-51` — rows `commands`, `paths` (§4.2).
- **Agent:** `senior-software-developer`.

### RT06 — Spike: reboot dry-run shape [TEST]

- **Build:** Serialize the CLI oracle's `system reboot --dry-run` and `rpc reboot --dry-run` outputs
  and compare them with the envelope the design expects; record the exact action in
  `docs/spikes/06-reboot-dry-run.md`.
- **Dev-steps:**
  - Red: write the expected `{dry_run:true,actions:[…]}` shape and the action fields.
  - Green: drive the pinned CLI's dry-run path only; assert no client/transport is constructed
    (`cli.py:129-133`).
  - Refactor: none; the capture is a fixture-shape record.
  - Validate: grep the probe's own log for an outbound request; there must be none.
- **Acceptance:** the probe records `method: reboot`, `xpath: Device`, `parameters.source: GUI`, the
  dry-run wrapper, and proves the capture sent nothing; no live modem connection is made
  (`cli.py:1619-1625`).
- **RFR-trace:** `RFR-7` — row `reboot` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT07 — Spike: fixture manifest and capture harness [TEST]

- **Build:** Compute SHA-256 for the 11 committed fixtures, draft
  `fixtures/python-sagemcom-api/manifest.json` and `scripts/fixtures-verify.sh`, and rehearse the
  agent-safe capture list (`login`, `getValue`, `wan`, dry-run reboot) with a redaction checklist in
  `docs/spikes/07-fixture-manifest.md`.
- **Dev-steps:**
  - Red: write the verifier's failing expectation (manifest missing) first.
  - Green: generate the manifest from `shasum -a 256 fixtures/python-sagemcom-api/*.json` (macOS) or
    `sha256sum` (Linux).
  - Refactor: make the script fail on a missing, extra, or changed file.
  - Validate: flip one byte in a scratch copy; the verifier must fail.
- **Acceptance:** the script re-computes every hash offline and exits 0; the checklist names the
  exempt write-only sentinels and the redaction regex; no real credential appears in the probe.
- **RFR-trace:** `RFR-72` — no parity rows; `PARITY.md` §5.1–§5.7.
- **Agent:** `shell-code-writer`.

### RT08 — Virtual-root workspace and three crate manifests [INFRA]

- **Build:** Root `Cargo.toml` (`resolver = "3"`, members `crates/*`, workspace package and
  dependencies per `DESIGN.md` §2) and three member manifests with `publish = false` on the API
  crate; `lib.rs`/`main.rs` stubs with `#![forbid(unsafe_code)]`.
- **Dev-steps:**
  - Red: write a test/assert that `cargo metadata` lists exactly three members.
  - Green: add the manifests until `cargo metadata` and `cargo check --workspace` pass.
  - Refactor: move shared keys to `[workspace.package]` and `[workspace.dependencies]`.
  - Validate: `cargo tree -p sagemcom-api` shows no CLI/daemon dependency.
- **Acceptance:** `cargo metadata` lists exactly three members; each inherits `edition.workspace = true`;
  the API crate has no CLI/daemon dependency (`CODE_STRUCTURE.md`, ADR-001).
- **RFR-trace:** `RFR-0` — no parity row.
- **Agent:** `config-writer`.

### RT09 — Quality configuration files [INFRA]

- **Build:** `rust-toolchain.toml`, `rustfmt.toml`, `clippy.toml`, `deny.toml`,
  `.config/nextest.toml` and the `[workspace.lints]` table; wire `cargo deny`, `cargo machete` and
  the `unsafe_code`/`unwrap_used` lints.
- **Dev-steps:**
  - Red: add a stub that violates `unwrap_used`; confirm clippy fails.
  - Green: add the lint table and the config files until the stub is rejected and the stubs pass.
  - Refactor: define `[profile.unit]` explicitly; the default profile selects nothing.
  - Validate: run the five tools on the stubs.
- **Acceptance:** `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo deny check`,
  `cargo machete` and `cargo nextest list` each exit 0 on the stubs; the negative stub fails clippy.
- **RFR-trace:** `RFR-0` — no parity row; `CI-AND-RELEASE.md` §4.2, §4.6.
- **Agent:** `config-writer`.

### RT10 — CI gate skeleton [INFRA]

- **Build:** `.github/workflows/gate.yml` with `fmt → clippy → rustdoc → nextest → coverage` and one
  `if: always()` aggregator job named `Gate success`; runner pinned to `ubuntu-24.04`, never
  `ubuntu-latest`.
- **Dev-steps:**
  - Red: push a branch with a deliberately failing test; observe the gate fail.
  - Green: add the jobs and the aggregator; the failing test stays red.
  - Refactor: add the whitelist check that fails when a needed job is `skipped`.
  - Validate: remove the failing test; the gate is green.
- **Acceptance:** a deliberately broken test fails the gate; a skipped heavy job fails the
  aggregator; no trigger-level `paths:` filter exists (`CI-AND-RELEASE.md` §3).
- **RFR-trace:** `RFR-73` — no parity row; `CI-AND-RELEASE.md` contract.
- **Agent:** `config-writer`.

### RT11 — `Transport` trait and `ReqwestTransport` [PORT]

- **Build:** The boxed-future `Transport` trait, `HttpRequest`/`HttpResponse` types, form encoding of
  `req=<json>`, the 15 s total timeout, redirects off, rustls TLS, and the `Python_Sagemcom` user
  agent.
- **Dev-steps:**
  - Red: write the wiremock/fake-server test asserting method, URL and form field.
  - Green: implement `ReqwestTransport` until the test passes.
  - Refactor: remove any `async-trait`; box the future explicitly.
  - Validate: feed non-UTF-8 bytes and assert they reach the decoder intact.
- **Acceptance:** the test asserts method, URL and form field; a non-UTF-8 body survives to the
  decoder; no `async-trait` is used (`DESIGN.md` §3.2–§3.3; `client.py:299-310`).
- **RFR-trace:** `RFR-14` — row `Legacy envelope` (§3.2).
- **Agent:** `tdd-rust-writer`.

### RT11A — CLI TLS flags [PORT]

- **Build:** The target-only global flags `--ca-cert <path>` (extra PEM trust anchor) and
  `--insecure` (disable certificate verification), plumbed through `cli.rs::GlobalArgs` into
  `ReqwestTransport`.
- **Dev-steps:**
  - Red: write the flag-wiring unit test and the unreadable-PEM test.
  - Green: add the flags and the TLS builder.
  - Refactor: one TLS-config builder shared by every command.
  - Validate: neither flag changes the rendered stdout bytes.
- **Acceptance:** a unit test proves `--ca-cert` adds the anchor and `--insecure` sets
  `danger_accept_invalid_certs`; an unreadable `--ca-cert` path exits 2 (`DESIGN.md` §3.2, §12.1,
  §12.6).
- **RFR-trace:** `RFR-38` — row `global flags` (§4.4).
- **Agent:** `tdd-rust-writer`.

### RT12 — SHA512 digest and envelope serializer [PORT]

- **Build:** `sha512(password)`, `sha512(user:nonce:pass_hash)` and
  `sha512(credential:request_id:cnonce:JSON:/cgi/json-req)`, plus `Envelope`/`WireAction` serializers
  with `session-id`/`auth-key` renames and compact output.
- **Dev-steps:**
  - Red: write the golden decoded-`req` test and the `hashlib` hex vector first.
  - Green: implement the digests and serializers.
  - Refactor: make action ids assign at send, not at construction.
  - Validate: change one password byte; every digest changes.
- **Acceptance:** the golden test compares decoded `req` JSON to the oracle shape; the digest hex
  matches the `hashlib` vector; action ids are assigned at send (`client.py:172-197,297-310`).
- **RFR-trace:** `RFR-12`, `RFR-14` — rows `SHA512`, `Legacy envelope` (§3.2).
- **Agent:** `tdd-rust-writer`.

### RT13 — Minimal `Client`: `login`, `logout` and `get_value_by_xpath` [PORT]

- **Build:** Wire the envelope, send via `Transport`, decode the reply, return the single-key value,
  set the session id/nonce; `logout` sends the legacy `logOut` action and leaves `session_id=-1`,
  `nonce=""`, `request_id=-1`.
- **Dev-steps:**
  - Red: replay `login_success`, `xpath_value` and `api_logout_legacy` fixtures in failing unit tests.
  - Green: implement the three methods.
  - Refactor: move the single-key unwrap behind one helper.
  - Validate: a legacy 401 maps to `ApiError::Unknown` (exit 4).
- **Acceptance:** a unit test replays `login_success`, `xpath_value` and `api_logout_legacy`; a
  legacy 401 maps to `ApiError::Unknown` / exit 4 — oracle-faithful, every non-200 status except 400
  and 404 (`client.py:254-266`); `login` sends one `logIn` action with `priority: true`
  (`client.py:555-642,575-585`). Note: an earlier draft of this sheet said a legacy 401 maps to
  `Authentication`; that was wrong — `crates/sagemcom-api/src/errors.rs:88-94` is correct.
- **RFR-trace:** `RFR-1`, `RFR-3` — rows `login`, `logout`, `get_value_by_xpath` (§3.1).
- **Agent:** `tdd-rust-writer`.

### RT14 — Fake-modem harness [TEST]

- **Build:** An `axum` server on `127.0.0.1:0` that parses the form, decodes `req`, dispatches on the
  first action method, returns a named fixture, records the request, and supports refused, timeout,
  500, invalid-JSON and non-UTF-8 modes.
- **Dev-steps:**
  - Red: write a test that starts the harness, sends one request and reads the recording.
  - Green: implement the server and the fixture dispatch.
  - Refactor: expose the recorded request as typed data.
  - Validate: every failure mode is reachable from `tokio::test`.
- **Acceptance:** the harness is usable from `tokio::test`; it binds only loopback; it records
  method, xpath and action count; no test opens a non-loopback socket (`DESIGN.md` §15.6).
- **RFR-trace:** `RFR-0` — no parity row; test infrastructure.
- **Agent:** `tdd-rust-writer`.

### RT15 — CLI root and minimal config [PORT]

- **Build:** The `clap` derive root with `--host`, `--user`, `--password`, `--config`, `--env-file`
  and a `get` subcommand; resolve flags → env → `.env` → `cli.toml` with host `192.168.1.1`, user
  `admin`.
- **Dev-steps:**
  - Red: write `assert_cmd` help tests and the four-layer precedence test.
  - Green: implement the root and the resolver.
  - Refactor: share one `Config` struct between parser and resolver.
  - Validate: a missing `cli.toml` is not an error when flags supply host/user.
- **Acceptance:** `sagemcom --help` and `sagemcom get --help` exit 0; a precedence test proves all
  four layers; no password appears in help output (`config.py:6,11-25`; `sr_client.py:134-147`).
- **RFR-trace:** `RFR-36`, `RFR-38` — rows `config`, `global flags` (§4.4).
- **Agent:** `tdd-rust-writer`.

### RT16 — Minimal output and exit mapping [PORT]

- **Build:** Compact JSON plus one newline on stdout, the ASCII-escaped `{"error":{…}}` envelope on
  stderr, and the mappings `Authentication → 3`, transport → 5, clap usage → 2.
- **Dev-steps:**
  - Red: write the golden stdout-bytes and stderr-bytes tests separately.
  - Green: implement the renderer and the mapping.
  - Refactor: one error-to-code function, no scattered `process::exit`.
  - Validate: a non-ASCII value proves stdout UTF-8 and stderr ASCII.
- **Acceptance:** the golden test asserts stdout and stderr bytes separately; a non-ASCII value proves
  the stream split; exit codes are asserted with `assert_cmd` (`output.py:95-142`, `cli.py:37`).
- **RFR-trace:** `RFR-31`, `RFR-32`, `RFR-35` — rows `-o json`, `errors`, `exit codes` (§4.4).
- **Agent:** `tdd-rust-writer`.

### RT17 — Walking-skeleton end-to-end test [TEST]

- **Build:** Drive `sagemcom get Device/DeviceInfo/SerialNumber` against RT14's fake modem over the
  real transport; assert the JSON body, trailing newline, exit 0, and the recorded request.
- **Dev-steps:**
  - Red: write `walking_skeleton_get_roundtrip` first; it fails with no binary.
  - Green: wire the CLI to the client until it passes.
  - Refactor: none beyond what the test forces.
  - Validate: perturb one envelope byte; the test must fail.
- **Acceptance:** the test is run and recorded from `cargo nextest run -P functional` in the PR — it
  is not in the CI merge gate, which runs the `unit` profile only — and is named
  `walking_skeleton_get_roundtrip`; it makes no non-loopback connection; it fails if the envelope or
  digest drifts; it asserts one `logIn` and one `getValue`.
- **RFR-trace:** `RFR-3`, `RFR-31` — rows `get_value_by_xpath`, `login`, `-o json`.
- **Agent:** `tdd-rust-writer`.

### RT18 — Operator live-read harness [TEST]

- **Build:** `scripts/capture/live-read.sh` that logs in (SHA512), reads one non-secret XPath, reads
  the WAN reply, and writes a redacted transcript with pin/date/firmware fields; it refuses to run
  without `SAGEMCOM_PASSWORD` and never prints the password or auth key.
- **Dev-steps:**
  - Red: write the `--dry-run` test that asserts zero network calls.
  - Green: implement the script with the redaction regex and a refusal guard.
  - Refactor: split the redaction into a tested function.
  - Validate: `--help` and `--dry-run` exit 0 with no network.
- **Acceptance:** `--help` and `--dry-run` exit 0 without network; the **operator** runs the live
  mode and commits the redacted transcript; no agent runs the live mode (`PARITY.md` §5.4–§5.7).
- **RFR-trace:** `RFR-1`, `RFR-3` — rows `login`, `get_value_by_xpath`, `get_wan_status`.
- **Agent:** `shell-code-writer` (operator executes).

### RT19 — Walking-skeleton record and build instructions [DOC]

- **Build:** `docs/spikes/walking-skeleton.md` (what ran, what was observed, which layers the slice
  crossed) and the README build section with the exact `cargo` commands and the fake-modem test
  command.
- **Dev-steps:**
  - Red: follow the current README on a fresh clone; record where it fails.
  - Green: write the commands that actually work.
  - Refactor: keep one canonical command block.
  - Validate: a fresh checkout reaches a green `cargo nextest run` by following it.
- **Acceptance:** a fresh checkout can follow the README to a green `cargo nextest run`; the record
  names the test and the coverage numbers actually observed.
- **RFR-trace:** `RFR-74` — no parity row; repository documentation.
- **Agent:** `senior-software-developer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-0` | RT01, RT08, RT09, RT14 | none (enablement) |
| `RFR-1` | RT13, RT18 | §3.1 `login`, `logout` (legacy owned by RT13; REST by RT32) |
| `RFR-3` | RT13, RT17, RT18 | §3.1 `get_value_by_xpath` |
| `RFR-7` | RT06 | §3.1 `reboot` (shape only) |
| `RFR-12` | RT12 | §3.2 `SHA512` |
| `RFR-14` | RT11, RT12 | §3.2 `Legacy envelope` |
| `RFR-28` | RT03 | §3.4 `Device`, `DeviceInfo` (mapping only) |
| `RFR-31` | RT04, RT16, RT17 | §4.4 `-o json`, `-o jsonl` |
| `RFR-32` | RT16 | §4.4 `errors` |
| `RFR-35` | RT16 | §4.4 `exit codes` |
| `RFR-36` | RT15 | §4.4 `config` |
| `RFR-38` | RT11A, RT15 | §4.4 `global flags` |
| `RFR-51` | RT05 | §4.2 `commands`, `paths` (provenance only) |
| `RFR-69` | RT02 | §6.4 control plane (shape only) |
| `RFR-72` | RT07 | `PARITY.md` §5 procedure |
| `RFR-73` | RT10 | `CI-AND-RELEASE.md` contract |
| `RFR-74` | RT19 | `docs/README.md` |

No task in this epic maps to zero traces; no trace appears here that is not defined in
`PROJECTPLAN.md` §4.0.

## 4 TDD protocol

Every task starts with a failing test in a profile the gate runs. Test-first order:
`-P unit` for pure logic and envelope shape, `-P integration` for the loopback fake modem,
`-P functional` for the end-to-end CLI slice, `-P smoke` only for `--help` boot checks. A probe task
(RT01–RT07) starts with its recorded expectation table and only then runs the command; the "test" is
the recorded command plus exit code.

Fixture sourcing: the 11 files under `fixtures/python-sagemcom-api/`. RT07's manifest records
`sha256`, `bytes`, `kind`, `capture`, `source_assertion`, `pin`. Never hand-copy a fixture; a
synthesized fixture is labelled `oracle: false` / `kind: "synthesized"` and cannot flip a row to
`match`.

Required negative/error matrix for this epic: legacy 401 → `Unknown` (exit 4); refused connection →
transport error (exit 5); clap usage → 2; non-UTF-8 body survives decoding; missing `cli.toml` with
flags present is not an error; a broken envelope fails `walking_skeleton_get_roundtrip`.

Coverage: `cargo llvm-cov nextest -P unit --branch --fail-under-lines 90` plus the JSON assert
`lines.percent >= 90 and branches.percent >= 90`; the test count from `cargo nextest list -P unit`
must be non-zero. The only exclusion is `src/main\.rs$`. Coverage is reported in the PR body with
the observed line/branch percentages and the executed-test count.

## 5 CI updates

- `RT10` adds `.github/workflows/gate.yml`: jobs `lint` (`fmt` + `clippy`), `docs` (`rustdoc`),
  `unit` (`nextest list` count assert + `nextest run -P unit`), `coverage` (`llvm-cov` + `jq`),
  and the aggregator `gate-success` named `Gate success`; trigger `pull_request`,
  `push: branches: [main]`, `workflow_dispatch`; no trigger-level `paths:`.
- Required context produced: **`Gate success`** (the only required context; `CI-AND-RELEASE.md` §5).
- `gitleaks`, `cargo deny`, `cargo machete`, `msrv` and `drift` jobs arrive in `RT123`; this epic
  runs those commands locally in the validation gate but does not add the jobs.
- `RT07` adds `scripts/fixtures-verify.sh`; the gate does not yet call it (arrives with RT123's
  `drift` job), but the script is runnable from `RE0.P1` onward.

## 6 Coding standards

Read: `CODINGSTANDARDS-RUST.md` (RS-1…RS-24), `CODINGSTANDARDS-SIMPLECODE.md`,
`CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`; for RT18 and RT07 also
`CODINGSTANDARDS-SHELL.md`; for RT03 `CODINGSTANDARDS-PYTHON.md`.

Repeat verbatim, in this sheet and in the prompt:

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
- **Branch / PR / merge gate** — `topic/re0-walking-skeleton`, one PR per epic, squash-merge, delete
  the branch; required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint and `unsafe` bans: `[workspace.lints]` denies `unsafe_code`, `unwrap_used`, `expect_used`,
`panic`, `todo`, `unimplemented`, `indexing_slicing`, `print_stdout`, `print_stderr`, `dbg_macro`.
Error types: typed `thiserror` in the library; `anyhow` only in binaries. Async boundary: `tokio`
current-thread in the CLI, multi-thread in the daemon; `Transport` is the only mocked I/O boundary.
Pin promotion: a dependency is added to `[workspace.dependencies]` with an exact pin on first use,
never speculatively.

## 7 Validation required

Run from a clean checkout at the branch head. `RE0.P0` tasks run their probe command and record the
exit code; from `RE0.P1` the repository gate is:

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo nextest list -P unit --locked --message-format json > "${TMPDIR:-/tmp}/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/unit-list.json"
cargo nextest run -P unit --locked --no-fail-fast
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

Epic-specific assertions, run in addition:

```sh
cargo nextest run -P functional -E 'test(=walking_skeleton_get_roundtrip)' --locked
cargo metadata --format-version 1 --no-deps | jq -e '[.packages[] | select(.name | startswith("sagemcom"))] | length == 3'
git -C vendor/python-sagemcom-api status --porcelain | wc -l    # expect 0
git -C vendor/saltrouter-cli status --porcelain | wc -l          # expect 0
git status --porcelain -- . ':(exclude)docs/spikes'              # RE0.P0 only; expect empty
```

All commands above must exit 0, except the two `wc -l` integrity checks, which must print `0`, and
the `RE0.P0` `git status` check, which must print nothing.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT01, RT02, RT04, RT06, RT11, RT11A, RT12, RT13, RT14, RT15, RT16, RT17 |
| `python-code-writer` | RT03 |
| `shell-code-writer` | RT07, RT18 |
| `config-writer` | RT08, RT09, RT10 |
| `senior-software-developer` | RT05, RT19 |
| operator (human) | executes RT18's live mode; no agent does |

Sequential-writer rule: one writer at a time within a compile unit (crate, module, project); parallel
only across disjoint units. RT08–RT10 touch the workspace manifests and configs and land before the
crate code that depends on them. RT11 → RT11A → RT12 are serial inside `sagemcom-api`; RT13 follows RT12.
RT15/RT16 are serial inside `sagemcom-cli`. RT17 depends on RT13, RT14, RT15 and RT16 all being
green.

## 9 PR & merge

- Branch `topic/re0-walking-skeleton`; one PR; squash-merge; delete the branch; never commit to
  `main`.
- PR body: the epic and phase, the `RTnn` list with each acceptance result, the `RFR-n` list with the
  parity row keys and the tier claimed, the observed coverage line/branch percentages and test
  count, the probe results (RT01–RT07) with `PASS`/`BLOCKING`, and any `OPEN:` decision with its
  evidence.
- Green-check policy: all required contexts green — `Gate success`. A skipped heavy job is a
  failure, not a pass. No merge on a red or missing context.
- The PR does not flip a parity row to `match` unless that row's gate test is in this PR and green;
  in RE0 only the walking-skeleton slice can be promoted.

## 10 Deployment steps

Nothing deploys from this epic. Repository artifacts land in this order:

1. probe records under `docs/spikes/` (RT01–RT07) — committed before any crate exists;
2. workspace manifests and quality configs (RT08–RT09);
3. `gate.yml` (RT10);
4. API transport/auth/client slices (RT11–RT13);
5. fake modem (RT14) and CLI root/output (RT15–RT16);
6. the walking-skeleton test (RT17) and the operator harness (RT18);
7. README build section and the walking-skeleton record (RT19).

The live-read transcript from RT18 is committed under `docs/captures/` by the operator, redacted,
and is not a CI input.

## 11 Exit criteria

`RE0.P0` Exit (M0):

- [ ] `docs/spikes/00-index.md` exists and maps all seven probes to their evidence file and status.
- [ ] Each probe file records what was run, the observed result, the decision unblocked, and any
      `BLOCKING:`.
- [ ] Every probe's index status reads `PASS` or `BLOCKING`; a failed probe names and blocks the
      task it de-risks.
- [ ] `git status` contains only `docs/spikes/` changes.
- [ ] No reboot code path exists; RT06 sent nothing.

`RE0.P1` Exit (M1):

- [ ] `cargo fmt --check`, `clippy -D warnings`, `rustdoc -D warnings`, `cargo nextest run` and
      coverage ≥90% line/branch all exit 0.
- [ ] All three crate manifests resolve; `cargo metadata` lists exactly three members.
- [ ] `walking_skeleton_get_roundtrip` is run and recorded from `cargo nextest run -P functional` in
      the PR (the CI merge gate is the `unit` profile only) and is green.
- [ ] The CLI prints compact JSON plus one newline and maps a legacy 401 to exit 4.

`RE0.P2` Exit:

- [ ] The operator's redacted transcript is committed under `docs/captures/`.
- [ ] Every value in it is redacted or explicitly non-secret.
- [ ] The walking-skeleton fixtures remain the only CI input.
- [ ] The live-read `BLOCKING:` row is recorded as cleared for M4.

Status line: `2026-12-06 — RE0 merged as PR #10 (squash a6443af); walking skeleton and operator live-read baseline done.`

## 12 Open questions & risks

**Open questions**

- `OPEN: fixture-captures directory name — docs/captures/ (PROJECTPLAN §3 RE0.P2) vs a fixtures/
  subtree — evidence: none exists yet; the plan names docs/captures/.` Chosen fallback: create
  `docs/captures/` exactly as the plan names it; record the choice in the RT18 PR.
- `OPEN: probe-file numbering — the plan names docs/spikes/01-toolchain.md … 07-fixture-manifest.md
  but docs/spikes/00-index.md does not exist yet — evidence: PROJECTPLAN §3 RE0.P0 Prove.` Chosen
  fallback: create `00-index.md` in RT01's PR listing all seven rows with `pending`, and update each
  row as its probe lands.

**Risks**

- `R-17` operator availability blocks RT18 — mitigation: the mocked walking skeleton proceeds
  without hardware; RT18 records the `BLOCKING:` and M1 is still met by the mocked slice.
- `R-4` pyhumps acronyms map unexpectedly — mitigation: RT03 pins the literal output before any serde
  name is written; unknown fields stay ignored.
- `R-5` float formatting breaks a byte claim — mitigation: RT04's corpus decides the tier; no `byte`
  claim without a matching corpus row.
- `R-1` an agent or test issues a live reboot — mitigation: RE0 has no reboot code path; RT06 is
  send-nothing; the rule is restated in the PR template.
- `R-14` fixture drift after a pin change — mitigation: RT07's manifest and verifier; a changed pin is
  a re-baseline, never a silent bump.

## Post-merge record (supersedes the counts above)

Recorded at `1c96b12` (the `topic/re1-request-pipeline` head, 2026-12-06), plus this PR's
documentation-only edits. The counts captured at `de57ec6` in `docs/spikes/walking-skeleton.md` —
164 `-P unit` / 24 `-P functional` tests, 93.52% lines / 95.00% branches — are superseded by the
observations below.

| Command | Observed |
|---|---|
| `cargo nextest list -P unit --locked` | 185 tests |
| `cargo nextest list -P functional --locked` | 25 tests |
| `cargo +nightly-2026-11-05 llvm-cov nextest -P unit --locked --branch --ignore-filename-regex 'src/main\.rs$' --fail-under-lines 90` | 185 tests passed; 94.77% lines |
| `cargo +nightly-2026-11-05 llvm-cov report --branch --json --ignore-filename-regex 'src/main\.rs$' --output-path target/llvm-cov.json` | wrote `target/llvm-cov.json` |
| `jq '.data[0].totals \| {lines: .lines.percent, branches: .branches.percent, branch_count: .branches.count}' target/llvm-cov.json` | `94.77401129943502` / `97.61904761904762` / 42 branches |

The gate (`--fail-under-lines 90` plus the 90/90 branch assert) passes at these numbers. `cargo audit`
is written without `--locked`: cargo-audit 0.23.0 rejects the flag with
`error: unexpected argument '--locked' found`.
