# PROJECTPLAN.md — sagemcom-cli-rs

**Project:** replace the two Python tools (`python-sagemcom-api`, `saltrouter-cli`) with one Rust
workspace: an async API library, a `sagemcom` CLI, and a `sagemcom-daemon` connectivity monitor with
a local REST control plane.
**Repo:** `mbuckaway/sagemcom-cli-rs` (PR-only `main`; branched per epic; squash-merge).
**Sources:** `python-sagemcom-api` `v1.6.0` = `3759c4c7c9d17a7d104587655f59173128aa16d1` (MIT) and
`saltrouter-cli` `2a1303c0e5c1b9fd779a87623be5ab954aae6255` (MIT), pinned in `docs/PINS.md`; the
`file:line` fact base is `docs/source-inventory.md`; the cutover matrix is `docs/PARITY.md`.
**Lens:** behaviour parity where an oracle exists; a named self-spec where it does not (the daemon);
vertical slices; every reboot path mocked in agent-run tests and exercised only by the operator.
**Status:** Phase 4 (execution) — RE0–RE14 are merged (RE13 P1 at `b9df370`; the operator install
RE13.P2 is blocked; RE14 at `82beb2e`, PR #31, its cutover audit NOT GREEN with five named open
blockers); RE15 is merged at `f0df99a` (PR #32) and is `blocked (P2 dry run
unexecuted)` — the tag-driven release dry run needs the operator's signing material and a tag. The
three crates exist (`sagemcom-api`, `sagemcom-cli`, `sagemcom-daemon`); the cutover gate stays CLOSED
until every in-scope row is `match` or a named `fixed`/exclusion (`PARITY.md` §8).

**Companion specs:**
[`ARCHITECTURE.md`](ARCHITECTURE.md) · [`DESIGN.md`](DESIGN.md) · [`PARITY.md`](PARITY.md) ·
[`source-inventory.md`](source-inventory.md) · [`CODE_STRUCTURE.md`](../CODE_STRUCTURE.md) ·
[`PINS.md`](PINS.md) · [`GROUND.md`](GROUND.md) · `CI-AND-RELEASE.md` (RT123) ·
`runbooks/` (RT124) · `epic-task-sheets/` and `execution-prompts/` (RT126).

**Plan realism.** This is a strangler, not a rewrite deadline: the Rust binaries install beside the
Python tools, and Python is removed only when every in-scope parity row is `match` or a named
`fixed`/exclusion (`PARITY.md` §8). A phase is done only when its **Exit** gate passes — a green
build with no test run, a `match` written before its gate test, or a mocked reboot reported as live
behaviour is a failure, not progress. The estimate is 127 tasks across 16 epics and 34 phases; the
first real phase is a walking skeleton, and no epic beyond it starts until that skeleton runs. The
plan does not assume hardware that the repo cannot prove: the seven `BLOCKING:` contracts inherited
from `PARITY.md` §7.3, plus the operator-availability dependency, are carried in §1.4 with the task
each one gates.

---

## 1. High-Level Overview

### 1.1 Fixed vocabulary

| Term | Meaning in this plan |
|---|---|
| **Epic** (`REn`) | An operator outcome, not a subsystem: something a person or a program can do when it lands. |
| **Phase** (`REn.Pm`) | A vertical slice inside one epic, iteration-sized, with Owner / Entry / Prove / Exit. |
| **Task** (`RTnn`) | An atomic unit for one writer agent, ≤~1 day, ≤~5 acceptance criteria, one parent phase. |
| **Dev-step** | Red → Green → Refactor → validate. The Pulumi exception does not apply here (no infrastructure code). |
| **Oracle** | One of the two pinned Python trees. Behaviour is read from the pin, never from memory. |
| **Parity row** | A row in `PARITY.md` §3–§4 (156 oracle rows) or §6 (44 daemon self-spec rows). |
| **RFR-n** | A port functional requirement in §4.0: the trace key from a task to one or more parity rows. |
| **Operator-gated** | The live action is performed only by the human operator, never by an agent or CI. |
| **Walking skeleton** | One job end-to-end through every layer it will ever cross, mocked at the network edge. |

The hard rule of the whole plan: **the agent never reboots the modem.** Every task that touches
`reboot` (`RT46`, `RT47`, `RT52`, `RT89`, `RT93`, `RT105`, `RT112`) mocks the call in tests and
carries the operator gate in its acceptance. `sagemcom system reboot` and `daemon reboot --yes`
exist for the operator; they are never executed by an agent.

### 1.2 Build philosophy

1. **Prove the wire first.** Envelope, digests and error strings are the contract; models and
   commands are downstream of them.
2. **One vertical slice at a time.** A phase touches transport, API, CLI/daemon and tests together.
   "Schema phase" / "API phase" splits are rejected.
3. **Mocked at the edge, real everywhere inside.** `Transport` is the only mocked I/O boundary; a
   fake modem on `127.0.0.1:0` exercises real `reqwest`, real serde and real CLI rendering.
4. **Tests are the gate.** Rust: `cargo nextest`, 90% line and 90% branch per crate, non-zero
   counts, no exclusions. Every phase Exit names the test or command that proves it.
5. **Reboot is a one-way door.** It is modelled as `ConnectorOnly`, never retried after send, and
   mocked in every automated test; the live proof is an operator transcript, not CI.

### 1.3 MVP vs post-port

- **MVP (M1–M4):** the walking skeleton, the API core (transport, SHA512 login, values, models),
  the CLI read surface (`get`, `status`, `info`, `hosts`, `wan`, the group reads) and the
  operator-gated live read baseline. At M4 the operator can read the modem with the Rust CLI.
- **Post-port (M5–M10):** CLI writes and destructive commands, the daemon (ladder, policy,
  lifecycle), the control plane and the CLI's daemon group, service packaging, full parity
  promotion, release automation and the documentation set.

"Post-port" is sequencing, not deferral: every item has tasks and an exit gate in this plan.

### 1.4 Scope, exclusions, change control, and carried blockers

**In scope now:** all 156 oracle rows (`PARITY.md` §3–§4); the 44 daemon self-spec rows
(`PARITY.md` §6); the 70 CLI leaves and 10 groups; four encryption methods plus REST and
`ApiMode::AUTO`; the one `config.toml`; the UDS control plane; user-level service packaging;
macOS ARM and Linux ARM/x86.

**Configuration model (2.0.0).** This replaces the former two-file model and rewrites ADR-008. There
is one file,
`$XDG_CONFIG_HOME/sagemcom/config.toml` or `~/.config/sagemcom/config.toml`, and it is the only
source of a setting; `cli.toml`, `daemon.toml` and `.env` are gone, and no environment variable sets
a setting. `modem.host`, `modem.user` and `modem.password` have no defaults. `sagemcom config set`
is the only durable write; only `--host`, `--user` and `--password` override for one run, and they
never write the file. The daemon loads the file at startup and on `POST /v1/reload`, never writes it,
and serves a redacted `GET /v1/config`. A missing file, loose mode, unknown key, newer
`schema_version` or empty required key makes a command that needs the configuration exit 8 with the
fix named. The definitive contract is `crates/sagemcom-config/src/{schema,template,validate}.rs`.

**Named exclusions (not tasks, recorded so they cannot read as forgotten):**
ICMP probes and root services (ADR-006/007); crates.io publication (ADR-001); gRPC (ADR-005);
Windows; `pretty`/`tsv`/`raw` byte parity (semantic by design, `PARITY.md` §7.2); `get_logs` byte
parity (semantic); `commands` output structure (semantic). `gui_xpaths.json` is bundled only if the
RT05 provenance probe clears it; otherwise `paths` is a named exclusion with a clear "catalog
unavailable" error and the command still exists.

**Carried `BLOCKING:` contracts** (each recorded in `PARITY.md` §7.3, which is authoritative; repeated
here with the task it gates, never resolved by guessing). Status as of the RE14 merge (`82beb2e`,
PR #31):

- `BLOCKING: REST /api/v1 parity has no hardware evidence — capture on REST firmware or amend the locked full-parity scope (plan Decision 2).` Gates only the flip of `RFR-19`–`RFR-21`; RE2.P2 proceeds under the owner's mock-only amendment (2026-12-06). **Open.**
- `BLOCKING: PortMapping has no oracle fixture or test — operator captures a read-only live reply, or the row becomes a semantic exclusion with that reason.` Gates the flip of `RFR-29`; RT41 proceeds with a synthesized fixture marked `oracle: false`. **Open.**
- **Resolved 2026-12-08 (RE3, RD-1/RD-3): `SpeedTestResult` has no oracle fixture or test.** The target parses the string `block_traffic` explicitly and formats the timestamp with an explicit UTC offset; the row is `fixed`, not `match`, and only a live capture would let it claim `match`.
- **Closed 2026-12-06 (RE4): the WanStatus xpath set** — the leaf set is `cli.py:892-916` and the committed live-readonly capture `wan_ip_data.json` carries every projected leaf; unknown leaves stay `None` (`PARITY.md:955`, §7.3). The row stays `unverified` only because no typed oracle method exists.
- **Closed 2026-12-06 (RT04): byte float formatting.** The float corpus passes; every float-bearing surface is `semantic`, so no `byte` claim depends on it (`docs/spikes/04-floats.md:6`).
- **Closed 2026-12-07 (RT05): `gui_xpaths.json` provenance.** The asset is not bundled; `paths` is a named exclusion (`RD-9`) and returns the typed error.
- **Closed 2026-12-06 (RT03): pyhumps acronym mapping.** The probe pins `SNMP`/`CLID`/`gui_firmware_version`/`guiapi_version`; the renames and tests are in the tree (`docs/spikes/03-pyhumps.md:6`).
- `BLOCKING: the live reboot acceptance test has not been executed — the operator must record the §5.5 transcript; no agent may run it.` Gates RT52/RT89/RT107 and M9 cutover. **Open.**
- **Cleared 2026-12-06: operator availability and credentials for the live read baseline** — the operator ran the live read; the redacted transcript is committed at `docs/captures/live-read-20261206T160458.txt`. Gates RE0.P2 (RT18) only.
- `BLOCKING: operator install targets unavailable — the macOS ARM or Linux machine (or the operator) is missing.` RE13.P2; gates PARITY §8 item 7 and the M9 cutover. **Open.**
- `BLOCKING: the policy Kani row is unverified until the nightly lane runs.` RE15/RT123; the two harnesses exist, the lane is not wired. **Open.**

**Change control.** A scope change updates this plan and the owning spec in the same PR. Required
work is never parked as "later", `TODO` or `TBD`; an unsettled question is `OPEN:` with options and
evidence, and a repo-unsettleable one is `BLOCKING:` with the exact decision. IDs are frozen: a new
task appends (`RTnn` with the next free number, or a letter suffix on the owning phase id such as
`RT11A` when the work belongs to an earlier phase, and the next free `RFR-n`), never renumbers.

**Open item carried into execution:** `OPEN: RFR register ownership — PARITY.md (the id-namespace contract) vs PROJECTPLAN.md §4.0 (this document) — evidence: PARITY.md §0.3 records "No RFR-n register exists in this repo … this matrix does not invent an RFR column"; chosen: the register lives in §4.0 with frozen IDs and cites the PARITY row keys; migrate it unchanged into PARITY.md at the next interop edit.`

### 1.5 Figures

Architecture diagrams (workspace, context, containers, login flow, ladder, policy state, control
plane, deployment) are indexed in `DESIGN.md` §0 and live under `docs/architecture/`. This plan adds
no diagram; the phase order is the critical path in §7.

---

## 2. EPICS

### 2.1 Register

| Epic | Outcome (operator view) | Size | Phases | Owns (crates/modules) |
|---|---|---|---|---|
| `RE0` | A contributor can build, test, and run one read through the whole stack against a fake modem | M | P0, P1, P2 | workspace; `transport.rs`, `auth.rs` (SHA512), `client.rs` (login/get); `sagemcom-cli` root; CI skeleton |
| `RE1` | A caller's request is authenticated, serialized and error-mapped exactly as the oracle does | M | P1, P2 | `transport.rs`, `action.rs` envelope, `errors.rs`, `session.rs`, `retry.rs` |
| `RE2` | An operator can log in against every firmware auth model and against REST | L | P1, P2 | `auth.rs`, REST login/cookie map, `ApiMode::AUTO` |
| `RE3` | An operator can read and write modem values as typed models | L | P1, P2 | `client.rs` value methods, `models.rs`, decamelize |
| `RE4` | An operator can download logs, read WAN state, and run the reboot/speed-test actions — reboot operator-gated | M | P1, P2 | `client.rs` logs/reboot/speed test/`get_wan_status`; `models.rs::WanStatus` |
| `RE5` | A caller can issue any raw XMO action (including batch) and use the library as a documented Rust API | M | P1, P2 | `action.rs` primitive, `lib.rs` public surface, crate README |
| `RE6` | An operator can run `sagemcom` and get the oracle's JSON, errors and exit codes | M | P1, P2 | `cli.rs`, `config.rs`, `output.rs`, `exit.rs`, `cache.rs` |
| `RE7` | An operator can read the modem's configuration across the read half of the 70-command surface | L | P1, P2, P3 | `commands.rs` read leaves; `commands`/`paths` |
| `RE8` | An operator can change configuration and run destructive commands behind `--yes`, with `--dry-run` previews | L | P1, P2, P3 | `commands.rs` write leaves; `system reboot` (operator-only live) |
| `RE9` | An operator can inspect and drive a running daemon from the CLI | S | P1 | `daemon_client.rs`; `sagemcom daemon` group |
| `RE10` | An operator can point the daemon at a modem and get a correct ladder decision | M | P1, P2 | `sagemcom-daemon` `config.rs`, `probes.rs`, `ladder.rs` |
| `RE11` | An operator can run the daemon continuously; it reboots only when policy allows | M | P1, P2 | daemon `main.rs` loop, re-login, `policy.rs`, reboot actuator |
| `RE12` | An operator can query and reconfigure a running daemon over the local socket | M | P1, P2 | `control.rs`, `state.rs` |
| `RE13` | An operator can install and remove the daemon as a user service on macOS ARM and Linux | S | P1, P2 | `service.rs`, static plist/systemd templates |
| `RE14` | A reviewer can prove every parity row is `match`, `fixed`, or a named exclusion | M | P1, P2 | `fixtures/`, `scripts/fixtures-verify.sh`, parity promotion ledger |
| `RE15` | A maintainer can ship a green-gated release with complete docs | M | P1, P2 | `.github/workflows/`, release scripts, `CI-AND-RELEASE.md`, runbooks, README |

### 2.2 Epic → deliverables → depends-on

| Epic | Primary deliverables | Depends on |
|---|---|---|
| `RE0` | workspace + quality configs + CI skeleton; SHA512 login/getValue; CLI `get`; fake modem; walking-skeleton e2e; operator live read transcript | — |
| `RE1` | request pipeline, full error taxonomy, session state, retry policies, contract suite | RE0 |
| `RE2` | MD5/MD5_NONCE/SHA512/NONE, probe order, REST login/cookies, AUTO fallback | RE1 |
| `RE3` | get/set value methods, decamelize, Device/DeviceInfo/PortMapping/SpeedTestResult, typed device reads | RE1, RE2 |
| `RE4` | reboot (mocked) + speed test + logs + WAN status | RE3 |
| `RE5` | action primitive, batch results, public surface + README | RE1, RE3 |
| `RE6` | clap root, config, output pipeline, exit codes, cache, login/logout | RE0 |
| `RE7` | read leaves (top-level + groups), `get/tree/describe/commands/paths` | RE3, RE4, RE6 |
| `RE8` | write leaves, `--yes`/`--dry-run`, system destructive commands | RE7 |
| `RE9` | UDS client + `daemon status/config/check-now/reboot/stop` | RE6, RE12 |
| `RE10` | daemon config, link/TCP/site probes, pure ladder decision | RE0 |
| `RE11` | daemon loop, login/re-login, policy, reboot actuator, cycle suite | RE3, RE4, RE10 |
| `RE12` | UDS server, status/config/check/reboot/stop, error envelope | RE11 |
| `RE13` | install/uninstall, plist/systemd templates, operator install record | RE9, RE11, RE12 |
| `RE14` | fixture manifest + verify script + capture harness; parity promotion and cutover audit | RE1–RE13 |
| `RE15` | full CI gate, release pipeline, `CI-AND-RELEASE.md`, runbooks, README, review findings | RE0–RE14 |

### 2.3 Status

Epics `RE0`–`RE14` are merged (RE13 P1; P2 is blocked; RE14's audit lists ten named blockers, five
open); `RE15` is merged at `f0df99a` (PR #32) and is `blocked (P2 dry run unexecuted)`; it is the last epic,
and M10 is not reached while that blocker is open.
Status advances only on a phase Exit gate; a task is `done` only when its acceptance is demonstrated
in the PR that owns it and the parity row it cites is promoted in that same PR (`PARITY.md` §2.3, §8
item 9).

**Status (2026-12-11):** `daemon.scheduled_reboot_secs` (periodic reboot) was added after RE15 as an
out-of-plan change: the key defaults to `0` (disabled) with range `0..=2592000`, and a non-zero value
reboots the modem on its own timer, independent of the ladder, bypassing `reboot_cooldown_secs` but
consuming the same `max_reboots_per_run` per-run cap. It is traced by the widened RFR-66
(config) and RFR-68 (policy) entries and promoted in `PARITY.md` §6.1/§6.3. No live reboot was
issued; the tests use the recording fake and a paused clock.

**Status (2026-12-11):** the local-time weekly reboot schedule landed. `daemon.scheduled_reboot_weekday`
(`mon`..`sun` or a full English name, case-insensitive) and `daemon.scheduled_reboot_time` (strict
`HH:MM`) default to `""`/disabled, are both-or-neither, and are mutually exclusive with a non-zero
`scheduled_reboot_secs`; the first fire is the next local occurrence after startup and is skipped on
a manual check or re-login cycle. Local time is DST-aware through the pinned `jiff` crate (a gap
resolves forward). Both keys are traced by RFR-66 and promoted in `PARITY.md` §6.1; the tests use
the recording fake and a paused clock, and no live reboot was issued. `sagemcom-daemon start` now
bootstraps the `gui/<uid>` domain, fixing the exit-64 failure.

**Status (2026-12-11):** the post-RE15 observability and delivery change landed. The daemon now writes
a size-based rotating log (`sagemcom-daemon.log` plus `.1`–`.4`, 10 MiB each; macOS
`~/Library/Logs/sagemcom-daemon.log`, Linux journald) selectable with `logging.file`/`logging.filter`
in `config.toml`, and logs one summary per cycle plus reboot lifecycle, control actions, startup and shutdown
(`DESIGN.md` §10.9). The reboot-cap key is a hard rename to `max_reboots_per_run` (the window was
always in-memory and per run), with the migration note in
`docs/runbooks/daemon-install.md`. `sagemcom-daemon start` was added and promoted in `PARITY.md` §6.6.
Distribution moved to a Homebrew cask on macOS and a signed apt repository on GitHub Pages for Linux,
with `arm64`/`amd64` plus a cross-compiled `armhf`; there is no CLI updater (`CI-AND-RELEASE.md` §6,
`docs/runbooks/updating.md`, `docs/runbooks/apt-repo.md`). No live reboot was issued.

The kickoff register's `E0`–`E15` are `RE0`–`RE15` here; the `RE`/`RT`/`RFR` prefixes are the frozen
port namespace (`docs/00-README.md` §ID namespace) and the source's own `E`/`T`/`FR` ids are never
aliased.

---

## 3. PHASES

Each phase carries **Owner**, **Entry**, **Prove** and **Exit**. Owners are roles; the writer agent
for each task is named in §4. `Prove` is a demonstration, never an intention. `Exit` is the checkable
subset that must hold before the next phase may start.

Phases are listed in epic order, not execution order. Execution order is the dependency table in
§2.2 plus the critical path in §7: `RE9.P1` starts only after `RE12.P2`, and `RE14` starts only when
its feeder epics are green.

### RE0.P0 — De-risk spikes (Phase 0)

**Owner:** Migration Lead; spike authors `tdd-rust-writer`, `python-code-writer`.
**Entry:** `docs/` set complete; both vendor trees at the pins and clean; `crates/` absent; no
credentials used.
**Prove:** `docs/spikes/00-index.md` maps each probe to its evidence file and status; every probe file
records **what was run**, **observed result**, **decision unblocked**, and any `BLOCKING:`. A failed
probe is recorded as-is and is not deleted.
**Exit:** all seven probes have a recorded result; the index status reads `PASS` or `BLOCKING` for
each, and a failed probe names and blocks the task it de-risks; no task after RT07 starts;
`git status` contains only `docs/spikes/`. RE0 ships **no reboot code path**: RT06 is a shape-only,
send-nothing capture, and no probe opens a live modem.

### RE0.P1 — Walking skeleton

**Owner:** `tdd-rust-writer` (API/CLI), `config-writer` (CI).
**Entry:** RE0.P0 Exit; RT02 (axum-UDS), RT03 (pyhumps) and RT04 (float) results available; RT01
toolchain probe PASS.
**Prove:** a functional test `walking_skeleton_get_roundtrip` launches `sagemcom --host
127.0.0.1:<port> --user <user> --password <test> get Device/DeviceInfo/SerialNumber` against the fake
modem from RT14; the real `reqwest` transport sends a SHA512 envelope; stdout is the fixture-derived
JSON plus one newline; exit code 0; no connection to any address outside loopback.
**Exit:** `cargo fmt --check`, `clippy -D warnings`, `rustdoc -D warnings`, `cargo nextest run` and
coverage ≥90% line/branch all exit 0; all three crate manifests resolve; the skeleton test is in the
gate; the CLI prints JSON and maps a 401 to exit 3.

### RE0.P2 — Operator-gated live read baseline

**Owner:** `shell-code-writer` writes the harness; the **operator** executes it.
**Entry:** RE0.P1 Exit; `BLOCKING` on operator credentials resolved; a rotated test password and a
non-secret getValue target are agreed.
**Prove:** the operator runs `scripts/capture/live-read.sh` and records a redacted transcript:
`login` (SHA512) → `getValue` on the non-secret target → the `wan` reply. The transcript names the
pin, the date, the host firmware and the redacted values; no secret appears.
**Exit:** the transcript is committed under `docs/captures/`; every value is redacted or explicitly
non-secret; the walking-skeleton fixtures remain the only CI input; the plan's live-read `BLOCKING`
row is cleared for M4.

### RE1.P1 — Request pipeline

**Owner:** `tdd-rust-writer`.
**Entry:** RE0.P1 Exit; the transport trait and envelope from RT11/RT12 are in place.
**Prove:** a fixture-driven unit suite drives each `XMO_*` description through the two-stage error
map and asserts the exact `ApiError` variant and message; a session reset on
`XMO_INVALID_SESSION_ERR` is asserted; an envelope golden test compares the decoded `req` JSON.
**Exit:** all request- and action-level rows in `PARITY.md` §3.3 have a named passing test; no error
path uses `unwrap`/`expect`; the session test proves `id=-1`, `nonce=""`, `request_id` reset.

### RE1.P2 — Policy and session resilience

**Owner:** `tdd-rust-writer`.
**Entry:** RE1.P1 Exit.
**Prove:** table-driven tests prove `Full` = 5 attempts, `ConnectorOnly` = 5 with a
`ServerDisconnected` after send *not* retried, `None` = 1; the auth/session layer re-logs in once and
retries; a reboot-shaped request is never sent twice.
**Exit:** the three policies and the auth layer each have a named in-gate test; the reboot-shaped
test asserts exactly one send; `PARITY.md` §3.2 retry row is promotable.

### RE2.P1 — Four-method auth

**Owner:** `tdd-rust-writer`.
**Entry:** RE1.P2 Exit; RT03 pyhumps result recorded (it does not block digests).
**Prove:** golden vectors computed from Python `hashlib` for MD5, MD5_NONCE, SHA512 and NONE match
the Rust hex strings byte-for-byte; the probe-order test proves MD5 → MD5_NONCE → SHA512 and stops on
`LoginRetry`.
**Exit:** four digest tests and two probe-order tests pass; NONE is a passthrough; the probe resets
the session only after success.

### RE2.P2 — REST and AUTO

**Owner:** `tdd-rust-writer`.
**Entry:** RE2.P1 Exit; the REST `BLOCKING` row is either evidenced by an operator capture or
explicitly recorded as semantic with a reason.
**Prove:** a fake modem serves `/api/v1/login`, `/logout`, `/device`, `/home`, `/hosts` and
`/device/reboot`; a `Set-Cookie` on an IP literal is stored and replayed; AUTO falls back legacy →
REST only for the two oracle conditions and restores legacy state when REST also fails.
**Exit:** REST and AUTO rows in `PARITY.md` §3.1–§3.2 are `match` or a recorded `fixed` with its RD;
the cookie test asserts both accept and reject cases; no REST test needs hardware.

### RE3.P1 — Value reads and writes

**Owner:** `tdd-rust-writer`.
**Entry:** RE2.P2 Exit.
**Prove:** `get_value_by_xpath` and `get_values_by_xpaths` replay the committed xpath fixtures
byte-for-byte; the xpath percent-encoding test asserts the oracle safe set; `set_value(s)` asserts
`str(value)` coercion and input-order action ids.
**Exit:** the four value-method rows in `PARITY.md` §3.1 have in-gate tests; mixed-error suppression
works per action; no test uses a live modem.

### RE3.P2 — Models and typed reads

**Owner:** `tdd-rust-writer`.
**Entry:** RE3.P1 Exit; RT03 acronym mapping pinned.
**Prove:** the decamelize walker maps every fixture key and drops unknown keys; Device/DeviceInfo
parse the committed fixtures; the fallback path requires `mac_address`; PortMapping/SpeedTestResult
parse synthesized fixtures (marked `oracle: false`); REST device/home/hosts parse their payloads.
**Exit:** all `PARITY.md` §3.4 model rows and the three typed-read §3.1 rows have named tests; RD-1
(`bool("false")`) has its regression test; the fallback test fails when the MAC is absent.

### RE4.P1 — Non-idempotent actions (reboot, speed test)

**Owner:** `tdd-rust-writer`.
**Entry:** RE3.P2 Exit; the policy layer from RE1.P2 is green.
**Prove:** the mocked reboot test asserts one `reboot` action on `Device` with `{"source":"GUI"}`, id
0, `ConnectorOnly`; a simulated `ServerDisconnected` after send produces zero retries; the REST
reboot posts `/api/v1/device/reboot`. The speed-test action asserts `BlockTraffic` and no retry after
send.
**Exit:** every reboot test in `DESIGN.md` §15.4 is present and mocked; no test opens a live
connection; the reboot rows are not promotable until a committed `reboot_dry_run.json` fixture exists
(RE14 capture list), and the live operator transcript remains outstanding.

### RE4.P2 — Logs and WAN status

**Owner:** `tdd-rust-writer`.
**Entry:** RE4.P1 Exit; the WanStatus `BLOCKING` decision recorded.
**Prove:** `get_logs` performs the `getVendorLogDownloadURI` action then a separate unauthenticated,
non-retried GET, asserted with a fake modem; `get_wan_status` parses an `IP_DATA` reply into
`WanStatus` and treats unknown leaves as absent.
**Exit:** logs and WAN rows have in-gate tests; the WAN fixture is the landed live-readonly capture
`fixtures/python-sagemcom-api/wan_ip_data.json` (`kind: live-readonly`,
`docs/captures/live-read-20261206T160458.txt:34`), not a synthesized `oracle: false` shape; RT52's
operator procedure is documented and the agent never runs it.

### RE5.P1 — Action primitive

**Owner:** `tdd-rust-writer`.
**Entry:** RE1.P1 Exit; RE3.P1 Exit.
**Prove:** the action builders produce the oracle's insertion-ordered wire objects; a multi-action
batch returns positional results with per-action `ok`/`error`; `getValue` unwraps a single-key reply
and returns a list for a multi-node predicate; `parse_json` retries after trailing-comma removal;
`get_many` chunks at 90; `rpc("reboot")` forces `{"source":"GUI"}`.
**Exit:** every §4.5 row has a named test; a dry-run test serializes actions and sends nothing; no
typed method regresses.

### RE5.P2 — Public surface

**Owner:** `tdd-rust-writer`.
**Entry:** RE5.P1 Exit.
**Prove:** `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` builds; the crate
README example runs as a network-free doctest; `lib.rs` exports exactly the documented public API;
`Debug` redacts the password and
session fields.
**Exit:** doctests pass; the README example is in the gate; no `pub` item is undocumented; the API
crate has no CLI/daemon dependency.

### RE6.P1 — CLI root and config

**Owner:** `tdd-rust-writer`.
**Entry:** RE0.P1 Exit.
**Prove:** `sagemcom --help` and every group help exit 0; global flags are accepted before and after
the subcommand; the one `config.toml` resolves from `--config`, then `$XDG_CONFIG_HOME`, then
`$HOME/.config`; `--host`/`--user`/`--password` override for this run and never write the file; a
missing file, loose mode, unknown key, newer `schema_version` or empty required key exits 8.
**Exit:** the path and override tests pass; setting `--output` does not change the file; no password
is printed in `--help` or a debug trace.

### RE6.P2 — Output, errors, cache, session commands

**Owner:** `tdd-rust-writer`.
**Entry:** RE6.P1 Exit; RT04 float decision recorded.
**Prove:** golden tests render the five formats; the error envelope is ASCII-escaped on stderr while
stdout stays UTF-8; the pipeline order redact → filter → limit → project → render is asserted;
`login`/`logout` write and clear a 0600 cache file named by the keyed HMAC; exit codes 0–7 map from
`ApiError`.
**Exit:** every §4.4 row has a named test; a non-ASCII value is present in a byte test; the cache
test asserts mode 0600 and a 16-hex key; RD-2 has its regression test.

**Status (2026-12-07):** RT60–RT66 are green. The root registers the ten groups as scaffolds with no
leaves yet (read leaves are RE7, write leaves RE8); `login`/`logout` are live against the fake modem;
the session cache is legacy-only (it stores a legacy `SessionState` and restores legacy mode, and the
daemon never reads it).

### RE7.P1 — Overview and service reads

**Owner:** `tdd-rust-writer`.
**Entry:** RE6.P2 Exit; RE3/RE4 methods green.
**Prove:** `status`, `info`, `hosts`, `wan`, `fiber`, `lan`, `dns`, `time`, `voice`, `usb` and the
read form of `leds` run against the fake modem and produce oracle-shaped JSON; a host row is
asserted field-by-field.
**Exit:** the 11 leaves have named functional tests; `wan` reuses `get_wan_status`; no command sends
a write action.
**Status (2026-12-08):** RT67–RT70 green. 818 unit / 110 functional / 1 doc test; 98.01 % lines /
93.49 % branches (unit+functional merged); 49 fixtures.

### RE7.P2 — Group reads

**Owner:** `tdd-rust-writer`.
**Entry:** RE7.P1 Exit.
**Prove:** `host show`, `wifi list/show/radios/clients/neighbors`,
`dhcp leases/reservations`, `portfw list`, `dmz show`, `firewall show`, `ddns show`, `upnp show`,
`diag arp/speedtest-results` and `system logs/accounts` each return the oracle row
shape; host resolution prefers active and accepts uid/MAC/IP/name.
**Exit:** every read leaf in §4.3 has a test; the host-resolution precedence test passes; a write
leaf is not registered until its RE8 task lands and no stub/placeholder command exists.
**Status (2026-12-08):** RT71–RT75 green. 818 unit / 110 functional / 1 doc test; 98.01 % lines /
93.49 % branches (unit+functional merged); 49 fixtures.

### RE7.P3 — Raw reads and self-introspection

**Owner:** `tdd-rust-writer`.
**Entry:** RE7.P2 Exit; RT05 provenance decision recorded.
**Prove:** `get`, `tree`, `describe`, `commands`, `paths` behave as the oracle: `get` returns scalar
or map, `tree` summarizes shape, `describe` reports value/type/writable/enum, `commands` lists every
registered clap node, `paths` searches the catalog or returns the named "catalog unavailable" error.
**Exit:** all five commands have tests; if the catalog is not bundled, the exclusion is recorded in
`PARITY.md` §7.2 and the command still exits with a typed error, never a panic.
**Status (2026-12-08):** RT76–RT79 green. 818 unit / 110 functional / 1 doc test; 98.01 % lines /
93.49 % branches (unit+functional merged); 49 fixtures. RT05 leaves the catalog unbundled; `paths`
returns the typed error and is a named exclusion in `PARITY.md` §7.2.

### RE8.P1 — Generic writes

**Owner:** `tdd-rust-writer`.
**Entry:** RE7.P3 Exit.
**Prove:** `set` parses `auto/str/int/bool/json` and emits a `setValue`; `add` emits `addChild` with
optional uid; `delete` emits `deleteChild` and exits 6 without `--yes`; `rpc` emits one action and
requires `--yes` for `reboot`/`reinitialize`; `batch` runs per-action and gates destructive actions.
`--dry-run` returns `{dry_run:true,actions:[…]}` and sends nothing.
**Exit:** every §4.5 write and §4.2 raw-write row has a test; a test asserts zero HTTP requests on
`--dry-run`; exit 6 is asserted for each destructive path.
**Status (2026-12-08):** RT80–RT82 green. 999 unit / 230 functional / 1 doc test; 71 fixtures;
mocked reboot only; live reboot deferred until all epics are complete and the operator is onsite;
merged at `07a8cdf`. Post-merge audit corrections (follow-up PR): 1008 unit / 252 functional /
1 doc test; 90 fixtures.

### RE8.P2 — Group writes

**Owner:** `tdd-rust-writer`.
**Entry:** RE8.P1 Exit.
**Prove:** host rename/set-type/forget, wifi set/radio-set/wps/scan, dhcp reserve/unreserve/set,
portfw add/rm/enable/disable, dmz set/off, firewall level/ping, ddns set, upnp on/off, the active
diag actions, `leds on/off`, `system factory-reset/password` each emit the oracle action and honour
`--dry-run`/`--yes`.
**Exit:** every write leaf in §4.3 has a test; destructive leaves exit 6 without `--yes`; no task
executes a live action.
**Status (2026-12-08):** RT83–RT88 green. 999 unit / 230 functional / 1 doc test; 71 fixtures;
mocked reboot only; live reboot deferred until all epics are complete and the operator is onsite;
merged at `07a8cdf`. Post-merge audit corrections (follow-up PR): 1008 unit / 252 functional /
1 doc test; 90 fixtures.

### RE8.P3 — System reboot (operator-gated)

**Owner:** `tdd-rust-writer` writes the command and the mocked test; the **operator** executes the
RT52 procedure against a live modem.
**Entry:** RE8.P2 Exit; the live-reboot `BLOCKING` decision recorded.
**Prove:** `sagemcom system reboot --dry-run` prints the exact `reboot` action and sends nothing;
`--yes` without `--dry-run` is refused in every agent-run test by a mock transport. The operator
script captures pre/post `reboot_count`/uptime and the modem's return.
**Exit:** the mocked test asserts one action and zero live sends; the operator transcript is
recorded or the cutover blocker stands; `PARITY.md` §8 item 10 (no agent reboot) passes its grep.
**Status (2026-12-08):** RT89 green. 999 unit / 230 functional / 1 doc test; 71 fixtures; mocked
reboot only; live reboot deferred until all epics are complete and the operator is onsite;
merged at `07a8cdf`. Post-merge audit corrections (follow-up PR): 1008 unit / 252 functional /
1 doc test; 90 fixtures.

### RE9.P1 — Control client and daemon commands

**Owner:** `tdd-rust-writer`.
**Entry:** RE12.P2 Exit (the endpoints exist); RE6.P2 Exit.
**Prove:** `sagemcom daemon status/config show/reload/check-now/stop` talk over a real UDS to a
fake daemon; the socket path is `control.socket_path` from the loaded `config.toml`, else the
platform default; a missing socket exits 5 with the typed network error; a 409 from `check-now` is
surfaced, not retried; `daemon reboot --yes` posts `{"confirm":true}` to a mock and is never run
live.
**Exit:** all six §6.5 rows have in-gate tests; no TCP listener exists; the 409 exit-code decision is
recorded.

### RE10.P1 — Config and probes

**Owner:** `tdd-rust-writer`.
**Entry:** RE0.P1 Exit.
**Prove:** `config.toml` parses with every default, rejects an unknown section or key, and validates
each field (`>0`, `>=0`, port range, 1..16 absolute site URLs); `modem.host`, `modem.user` and
`modem.password` are required and have no defaults; the password lives in the 0600 file and never
appears in `Debug` or a log; the link predicate skips loopback/link-local; TCP and site probes honour
`probe_timeout_secs`.
**Exit:** every §6.1 row has a unit test; every probe has a unit/integration test with no live
network; an empty required key exits 8 with the fix named.
**Status (2026-12-08):** green — 13/13 §6.1 rows `match` with named `-P unit` tests; 1152 unit /
260 functional / 1 doc test; 97.81 % lines / 94.23 % branches; the delivered boundary is `init` plus
the startup prelude (config path, validation, secret) — no loop, no actuator, no reboot call.

### RE10.P2 — Ladder decision

**Owner:** `tdd-rust-writer`.
**Entry:** RE10.P1 Exit.
**Prove:** the pure `decide` function is driven with paused time: link-down skips with the counter
unchanged; modem-down short-circuits; WAN `Down`/transport error counts; WAN `Unknown` does not count
alone; sites fail only when all fail; one failure per cycle; success resets.
**Exit:** each §6.2 row has a named unit test; the function is clock-free; `POST /v1/check` can call
it without a modem (RT110).
**Status (2026-12-08):** green — 5/5 §6.2 rows `match` (`ladder::tests::*` unit, `probes::test_*`
integration); `decide` is pure and clock-free over `LadderInput`; the daemon matrix stands at 18
`match` / 22 `unverified` of 40; 1152 unit / 260 functional / 1 doc test; 97.81 % lines /
94.23 % branches. The boundary stops at the pure function: no loop, no actuator, no reboot call —
RE11 owns the runtime.
**Status (2026-12-09):** RE11, RE12 and RE9 promoted the rest of the daemon runtime, control and CLI
rows; the daemon matrix now stands at 37 `match` / 3 `unverified` of 40 (1 policy-Kani row and the
2 service rows).

### RE11.P1 — Cycle loop and lifecycle

**Owner:** `tdd-rust-writer`.
**Entry:** RE10.P2 Exit; RE3/RE4 API methods green.
**Prove:** the daemon logs in once, runs a cycle on the interval, coalesces a tick during a cycle,
re-logs in on an auth/session error without counting a failure, and shuts down on SIGTERM/SIGINT
within the deadline; the in-memory session never touches the CLI cache.
**Exit:** a functional test with a mock modem proves no overlap and clean shutdown; three
consecutive re-login failures exit 3; no test uses a live modem.

### RE11.P2 — Policy and reboot actuator

**Owner:** `tdd-rust-writer`.
**Entry:** RE11.P1 Exit.
**Prove:** threshold → one reboot and counter 0; cooldown freezes counting without extending; the
rolling 24 h cap refuses the 13th reboot; the actuator calls the API's `reboot` through a mock and is
never triggered by a link-down cycle; Kani proves totality and the “no reboot while cooling/at cap”
property.
**Exit:** every §6.3 row has a unit test; the cycle suite asserts exactly one reboot at N failures
and zero on link-down; the Kani harness runs in the nightly job, not the normal gate.

### RE12.P1 — Socket server

**Owner:** `tdd-rust-writer`.
**Entry:** RE11.P1 Exit.
**Prove:** the server creates the parent 0700, unlinks a stale socket, binds, chmods 0600, serves,
and unlinks on clean shutdown; a live socket is never unlinked; there is no TCP listener.
**Exit:** an integration test asserts the mode bits and the stale/live distinction; a second daemon
on the same socket exits with a clear error.

### RE12.P2 — Endpoints

**Owner:** `tdd-rust-writer`.
**Entry:** RE12.P1 Exit.
**Prove:** real-UDS integration tests cover `GET /v1/status`, `GET /v1/config`,
`POST /v1/reload`, `POST /v1/check` (409 when busy), `POST /v1/reboot` (400 without confirm, 202
with, 409 at cap, mocked client), `POST /v1/stop` (200 then unlink), and the error envelope; a
restart-required field lists the settings that only a restart can apply.
**Exit:** every §6.4 row has an in-gate test; the reboot endpoint is mock-only; the status body is
UTC RFC 3339 without `chrono`.

### RE13.P1 — Install artifacts

**Owner:** `tdd-rust-writer`.
**Entry:** RE11.P2 and RE12.P2 Exit.
**Prove:** `sagemcom config init` writes a commented `config.toml` (mode 0600) and refuses to
overwrite without `--force`; `install` renders a valid LaunchAgent plist on macOS and a valid
`systemd --user` unit on Linux, prints the enable command, and never starts the service; `uninstall`
removes the unit/plist and leaves config/logs.
**Exit:** template-rendering tests pass on both platforms (golden files); no `plist` crate, no
`sd-notify`; the rendered unit passes `systemd-analyze verify` where available.

### RE13.P2 — Operator install acceptance

**Owner:** `senior-software-developer` writes the runbook; the **operator** installs.
**Entry:** RE13.P1 Exit; target machines available (macOS ARM; Linux ARM/x86).
**Prove:** the operator installs, starts, inspects with `sagemcom daemon status`, stops and uninstalls
on each platform; the record includes the exact commands and the journal/log path.
**Exit:** `docs/runbooks/daemon-install.md` records both platforms; the service is not left running
after the test; `PARITY.md` §6.7 operator condition is checked.

### RE14.P1 — Fixture manifest and capture

**Owner:** `tdd-rust-writer` (manifest verifier) + `shell-code-writer` (capture scripts).
**Entry:** every feeder epic green; RT07 fixture procedure result available.
**Prove:** `fixtures/python-sagemcom-api/manifest.json` records per-fixture SHA-256, capture command,
pin and kind; `scripts/fixtures-verify.sh` passes offline; the capture harness performs the agent-safe
captures (`login`, `getValue`, `wan`, `--dry-run reboot`) and redacts every secret; synthesized
fixtures are labelled `oracle: false`.
**Exit:** `fixtures-verify` exits 0 with no network; every committed fixture has a manifest row; no
secret appears in any fixture or transcript.

### RE14.P2 — Parity promotion and cutover audit

**Owner:** `senior-software-developer` (audit) with `tdd-rust-writer` (promotion PRs).
**Entry:** RE14.P1 Exit; every epic's gate tests green.
**Prove:** a promotion ledger records, per row, the gate test in its declared profile and the PR of
the commit that last touched the row; the audit re-counts 156 oracle rows + 40 daemon rows and lists
every `unverified`/`mismatch` row and every carried blocker; a sweep of `crates/`, `scripts/` and
`.github/` for `reboot` finds only mocks, `--dry-run`, field names, the production actuator and the
operator script.
**Exit:** the audit is green **or** lists every named blocker (the 13 oracle and 1 daemon
`unverified` rows, REST, PortMapping, the live reboot, RE13.P2 and the Kani row); every carried
`BLOCKING` item is closed by evidence or recorded as a cutover blocker; the gate totals table is
re-derived, not copied.

### RE15.P1 — CI gate

**Owner:** `config-writer`.
**Entry:** RE0.P1 Exit; each epic adds its jobs as it lands.
**Prove:** the gate workflow runs fmt → gitleaks → clippy → rustdoc → `cargo test --doc` →
nextest `-P unit` → coverage (90/90 line+branch, non-zero) → `cargo deny` → `cargo machete` → MSRV;
every gate workflow ends in an `if: always()` aggregator that fails when the path filter fired and
the heavy job was skipped; no trigger-level `paths:` filter exists.
**Exit:** a deliberately failing test fails the gate; a skipped heavy job fails the aggregator; the
required contexts match `CI-AND-RELEASE.md`.

### RE15.P2 — Release and docs

**Owner:** `config-writer` (pipeline), `senior-software-developer` (docs).
**Entry:** RE14.P2 Exit; RE15.P1 Exit.
**Prove:** the release workflow is tag-driven, asserts tag == workspace version and tag ancestor of
`main`, builds in the pinned glibc container with a `GLIBC <=` assert, publishes `SHA256SUMS` +
minisign, and has a round-trip job that re-downloads and verifies; `CI-AND-RELEASE.md`, the runbooks,
the README, the epic sheets and the execution prompts exist and are consistent with this plan.
**Exit:** a dry-run release on a pre-release tag passes every job; every doc link resolves; the
`REVIEW-FINDINGS.md` ID-integrity row is green; no doc states a not-yet-built guard as a fact.

---

## 4. DETAILED TASK BREAKDOWN

**KIND legend:** `NEW` (new behaviour with neither an oracle nor a named spec), `PORT` (behaviour
reproduced from a pinned oracle or, where no oracle exists, from the named self-spec in `DESIGN.md`
§10–§11 — every daemon task carries a spec citation), `INFRA` (workspace, CI, packaging), `TEST` (a
proof artifact: suite, harness, spike), `DOC` (documentation or an operator procedure). `NEW` is
reserved for a future surface with no oracle and no spec; none exists today, so none is tagged `NEW`.

**Task form.** Each bullet names its trace (`RFR-n`) and its writer agent. Acceptance is checkable by
a test, a command, or a recorded parity row — never by opinion. A task with a conjunction in its
title is two tasks; none is written that way here.

### 4.0 Port functional requirement register (RFR)

`PARITY.md` has no RFR column (`PARITY.md` §0.3); this register is the plan's trace layer over the
parity rows. Each entry names the `PARITY.md` section and the row keys it covers; the row keys are the
leading symbol/command of the row's `contract` cell. IDs are frozen; new entries take the next free
`RFR-n`.
The placement `OPEN:` is recorded in §1.4.

| RFR | Requirement | PARITY rows covered | Tasks |
|---|---|---|---|
| `RFR-0` | Port enablement: workspace builds, quality configs, fake-modem harness | — (ADR-001/002; `CODE_STRUCTURE.md`) | RT08, RT09, RT14 |
| `RFR-1` | `login` / `logout` (legacy `Client::logout`/`api_logout_legacy` + REST) | §3.1 `login`, `logout` | RT13, RT18, RT32 |
| `RFR-2` | Encryption-method probe order and lockout stop | §3.1 `get_encryption_method` | RT30, RT31 |
| `RFR-3` | `getValue` single and multi reads | §3.1 `get_value_by_xpath`, `get_values_by_xpaths` | RT13, RT17, RT35, RT36, RT38 |
| `RFR-4` | `setValue` single and multi writes | §3.1 `set_value_by_xpath`, `set_values_by_xpaths` | RT37, RT38 |
| `RFR-5` | Typed device reads: device info, hosts, port mappings | §3.1 `get_device_info`, `get_hosts`, `get_port_mappings` | RT42, RT43, RT44, RT45 |
| `RFR-6` | Log download: URI action then second GET | §3.1 `get_logs` | RT49, RT51 |
| `RFR-7` | Reboot action shape, policy, REST path — operator-gated live | §3.1 `reboot` | RT46, RT47, RT52, RT89, RT93, RT105, RT112 |
| `RFR-8` | Speed-test action and result parsing | §3.1 `run_speed_test`, `get_speed_test_results` | RT48, RT51 |
| `RFR-9` | WAN status from `IP_DATA` | §3.1 `get_wan_status` | RT50, RT51, RT103 |
| `RFR-10` | MD5 digest family | §3.2 `MD5` | RT28, RT31 |
| `RFR-11` | MD5_NONCE digest family | §3.2 `MD5_NONCE` | RT28, RT31 |
| `RFR-12` | SHA512 digest family | §3.2 `SHA512` | RT12, RT31 |
| `RFR-13` | NONE passthrough | §3.2 `NONE` | RT29, RT31 |
| `RFR-14` | Envelope shape and compact serialization | §3.2 `Legacy envelope` | RT11, RT12, RT27 |
| `RFR-15` | `logIn` `priority`/`persistent` divergence by mode | §3.2 `Legacy logIn priority`, `Legacy logIn persistent` | RT24, RT27 |
| `RFR-16` | Request id and cnonce ranges/wrap | §3.2 `request id`, `cnonce` | RT24, RT27 |
| `RFR-17` | Session state and invalid-session reset | §3.2 `session state` | RT23, RT26 |
| `RFR-18` | Retry policies Full / ConnectorOnly / None + auth layer | §3.2 `Full`, `ConnectorOnly`, `None` | RT25, RT26, RT27 |
| `RFR-19` | REST `/api/v1` endpoints | §3.2 `REST /api/v1` | RT32, RT34, RT44 |
| `RFR-20` | REST cookie accept/replay on IP literal | §3.2 `REST cookie policy` | RT32, RT34 |
| `RFR-21` | `ApiMode::AUTO` legacy-first fallback and restore | §3.2 `ApiMode::AUTO` | RT33, RT34 |
| `RFR-22` | Request-level error map + catch-equivalence | §3.3 `XMO_AUTHENTICATION_ERR`, `XMO_ACCESS_RESTRICTION_ERR`, `XMO_MAX_SESSION_COUNT_ERR`, `XMO_LOGIN_RETRY_ERR`, `any other description` | RT20 |
| `RFR-23` | Action-level error map | §3.3 `XMO_NON_WRITABLE_PARAMETER_ERR`, `XMO_INVALID_PATH_ERR`, `XMO_UNKNOWN_PATH_ERR` | RT21 |
| `RFR-24` | Invalid-session error resets state before raising | §3.3 `XMO_INVALID_SESSION_ERR` | RT20, RT23 |
| `RFR-25` | Transport and REST status-code mapping | §3.3 `transport status`, `REST status` | RT22 |
| `RFR-26` | `ignore_unknown_paths` suppresses only unknown-path errors | §3.3 `ignore_unknown_paths` | RT21, RT36 |
| `RFR-27` | `Authentication <: Unauthorized` catch-equivalence | §3.3 `AuthenticationException <: UnauthorizedException` | RT20 |
| `RFR-28` | Device/DeviceInfo models and decamelize | §3.4 `Device`, `DeviceInfo` | RT39, RT40, RT45 |
| `RFR-29` | PortMapping/SpeedTestResult models (RD-1) | §3.4 `PortMapping`, `SpeedTestResult` | RT41, RT45, RT48 |
| `RFR-30` | WanStatus model | §3.4 `WanStatus` | RT50, RT51 |
| `RFR-31` | Output formats json/pretty/jsonl/tsv/raw | §4.4 `-o json`, `-o pretty`, `-o jsonl`, `-o tsv`, `-o raw` | RT16, RT62, RT65 |
| `RFR-32` | stderr error envelope, ASCII-escaped | §4.4 `errors` | RT16, RT63, RT65, RT113 |
| `RFR-33` | Redaction key-suffix rule + exempt sentinels + `--show-secrets` | §4.4 `redaction`, `--show-secrets` | RT62, RT65 |
| `RFR-34` | Filter, limit, project | §4.4 `filter`, `limit`, `project` | RT62, RT65 |
| `RFR-35` | Exit codes 0–7 | §4.4 `exit codes` | RT16, RT63, RT65, RT92 |
| `RFR-36` | Configuration is one `config.toml`; `--config` selects it and `--host`/`--user`/`--password` override for one run | §4.4 `config` | RT15, RT61, RT65 |
| `RFR-37` | Session cache: XDG, 0600, keyed-HMAC name, no TTL | §4.4 `cache` | RT64, RT65 |
| `RFR-38` | Global flags accepted before/after subcommand; only `--host`/`--user`/`--password` override a setting, and `--config` selects the file | §4.4 `global flags` | RT11A, RT15, RT60 |
| `RFR-39` | Destructive commands require `--yes`, else exit 6 | §4.4 `destructive commands` | RT81, RT82, RT83, RT85, RT87, RT88 |
| `RFR-40` | `--dry-run` prints actions and sends nothing | §4.4 `--dry-run` | RT82, RT88 |
| `RFR-41` | `host` group (4 leaves) | §4.1 `host`, §4.3 `host show/rename/set-type/forget` | RT71, RT79, RT83, RT88 |
| `RFR-42` | `wifi` group (9 leaves) | §4.1 `wifi`, §4.3 `wifi list/show/set/radios/radio-set/clients/wps/scan/neighbors` | RT72, RT79, RT84, RT88 |
| `RFR-43` | `dhcp` group (5 leaves) | §4.1 `dhcp`, §4.3 `dhcp leases/reservations/reserve/unreserve/set` | RT73, RT79, RT85, RT88 |
| `RFR-44` | `portfw` group (5 leaves) | §4.1 `portfw`, §4.3 `portfw list/add/rm/enable/disable` | RT73, RT79, RT85, RT88 |
| `RFR-45` | `dmz` group (3 leaves) | §4.1 `dmz`, §4.3 `dmz show/set/off` | RT74, RT79, RT86, RT88 |
| `RFR-46` | `firewall` group (3 leaves) | §4.1 `firewall`, §4.3 `firewall show/level/ping` | RT74, RT79, RT86, RT88 |
| `RFR-47` | `ddns` group (2 leaves) | §4.1 `ddns`, §4.3 `ddns show/set` | RT74, RT79, RT86, RT88 |
| `RFR-48` | `upnp` group (3 leaves) | §4.1 `upnp`, §4.3 `upnp show/on/off` | RT74, RT79, RT86, RT88 |
| `RFR-49` | `diag` group (8 leaves) | §4.1 `diag`, §4.3 `diag ping/traceroute/nslookup/arping/dhcp-servers/arp/speedtest/speedtest-results` | RT75, RT79, RT86, RT88 |
| `RFR-50` | `system` group (5 leaves) | §4.1 `system`, §4.3 `system reboot/factory-reset/password/logs/accounts` | RT75, RT79, RT87, RT89 |
| `RFR-51` | `commands` and `paths` self-introspection | §4.2 `commands`, `paths` | RT77, RT78, RT79 |
| `RFR-52` | `get`, `tree`, `describe` raw reads | §4.2 `get XPATH`, `tree XPATH`, `describe XPATH` | RT76, RT78 |
| `RFR-53` | `set`, `add`, `delete`, `rpc`, `batch` | §4.2 `set`, `add`, `delete`, `rpc`, `batch` | RT80, RT81, RT82, RT88 |
| `RFR-54` | `login` / `logout` CLI commands | §4.2 `login`, `logout` | RT66 |
| `RFR-55` | `status`, `info` | §4.2 `status`, `info` | RT67, RT78 |
| `RFR-56` | `hosts` | §4.2 `hosts` | RT68, RT78 |
| `RFR-57` | `wan`, `fiber`, `lan` | §4.2 `wan`, `fiber`, `lan` | RT69, RT78 |
| `RFR-58` | `dns`, `time`, `voice`, `usb` | §4.2 `dns`, `time`, `voice`, `usb` | RT70, RT78 |
| `RFR-59` | `leds` read/write | §4.2 `leds` | RT70, RT78, RT87 |
| `RFR-60` | Action builders and wire insertion order | §4.5 `action`, `set_action`, `add_action`, `delete_action` | RT53 |
| `RFR-61` | Batch request and positional results | §4.5 `request(actions)` | RT54 |
| `RFR-62` | Action parse, unwrap, multi-node, capability | §4.5 `_parse_action`, `getValue multi-node`, `unwrap_value`, `getValue capability` | RT55 |
| `RFR-63` | `parse_json` trailing-comma retry | §4.5 `parse_json` | RT56 |
| `RFR-64` | `rpc` primitive and reboot parameter override | §4.5 `rpc` | RT57 |
| `RFR-65` | `get_many` chunking and failure behaviour | §4.5 `get_many` | RT56 |
| `RFR-66` | `config.toml` schema, defaults, required keys and validation, including the periodic and weekly reboot keys | §6.1 all 14 rows | RT95, RT96, RT100 |
| `RFR-67` | Ladder: link, modem, WAN, sites, one failure/cycle | §6.2 all 5 rows | RT97–RT103 |
| `RFR-68` | Policy: threshold, cooldown, rolling cap, manual reboot, scheduled timer, Kani | §6.3 all 6 rows | RT104, RT105, RT106, RT107, RT112 |
| `RFR-69` | Control plane: UDS lifecycle, endpoints, error body | §6.4 all 8 rows | RT108–RT114 |
| `RFR-70` | CLI `daemon` group (6 commands) | §6.5 all 6 rows | RT90–RT94 |
| `RFR-71` | Service `init`/`install`/`uninstall` | §6.6 all 3 rows | RT115, RT116, RT117 |
| `RFR-72` | Fixture manifest, capture harness, promotion ledger | `PARITY.md` §5 (procedure, not rows) | RT07, RT118–RT122 |
| `RFR-73` | CI gate and release pipeline | `CI-AND-RELEASE.md` contract (§3–§11) | RT10, RT123, RT124 |
| `RFR-74` | Repository documentation set and operator runbooks | `docs/README.md`; `CI-AND-RELEASE.md` §3–§11 | RT19, RT117, RT125, RT126 |

**Row-coverage arithmetic (checked at authoring; re-checked in RT122):**

| PARITY section | Rows | RFR entries |
|---|---:|---|
| §3.1 public methods | 15 | RFR-1 – RFR-9 |
| §3.2 auth/envelope/session/retry | 14 | RFR-10 – RFR-21 |
| §3.3 error map | 13 | RFR-22 – RFR-27 |
| §3.4 models | 5 | RFR-28 – RFR-30 |
| §4.1 groups | 10 | RFR-41 – RFR-50 |
| §4.2 top-level leaves | 23 | RFR-51 – RFR-59 |
| §4.3 group leaves | 47 | RFR-41 – RFR-50 |
| §4.4 output/redaction/exit/config/cache | 17 | RFR-31 – RFR-40 |
| §4.5 raw-action primitives | 12 | RFR-60 – RFR-65 |
| **Oracle total** | **156** | — |
| §4.4 target-only config TLS row (not an oracle row) | 1 | RFR-38 |
| §6.1 config | 14 | RFR-66 |
| §6.2 ladder | 5 | RFR-67 |
| §6.3 policy | 6 | RFR-68 |
| §6.4 control plane | 8 | RFR-69 |
| §6.5 CLI daemon group | 6 | RFR-70 |
| §6.6 service | 5 | RFR-71 |
| **Daemon self-spec total** | **44** | — |
| **Grand total** | **201** | 0 orphan rows |

`RFR-0` and `RFR-72`–`RFR-74` are enablement/documentation traces with no parity row; they are
deliberately non-oracle and are listed here so the “every RFR has a task” check is exact.

---

### RE0 — A contributor can build, test, and run one read through the whole stack

#### RE0.P0 — De-risk spikes

- **RT01 [TEST]** Spike: edition-2024 workspace and MSRV. Create a throwaway virtual workspace with
  three empty crates (`cargo new --lib/v2` semantics) and prove `cargo build`, `cargo fmt --check`
  and `cargo clippy -D warnings` pass on rustc 1.100.1 with `edition = "2024"`, `resolver = "3"`,
  `rust-version = "1.88"`. *Acceptance:* the probe records the exact `rustc -V`, every command's
  exit code, and the MSRV accepted by `cargo hack`; the throwaway tree is deleted, the result is
  committed under `docs/spikes/01-toolchain.md`. *RFR-0.* `tdd-rust-writer`.
- **RT02 [TEST]** Spike: `axum` over `UnixListener`. Prove a minimal `axum` 0.8 router serves
  `GET /v1/status` over `tokio::net::UnixListener` in a test; if `axum::serve` does not accept the
  listener, prove the short `hyper` `http1` accept loop instead. *Acceptance:* the probe records
  which shape compiles and runs, the exact dependency versions, and whether socket mode 0600 is set
  before the first accept (`DESIGN.md` §11.1, Q6). *RFR-69.* `tdd-rust-writer`.
- **RT03 [TEST]** Spike: pyhumps acronym mapping. Run the pinned Python oracle's `humps.decamelize`
  on `SNMP`, `CLID`, `gui_firmware_version`, `guiapi_version` and the 37 `Device`/`DeviceInfo`
  fixture keys, printing the exact outputs. *Acceptance:* the probe file records the command and the
  literal output; the serde rename list is fixed from the output, not from memory
  (`source-inventory.md:55-57`). *RFR-28.* `python-code-writer`.
- **RT04 [TEST]** Spike: float-formatting corpus. Emit the same float values through Python
  `json.dumps(..., separators=(",",":"))` and Rust `serde_json` with `preserve_order`, including
  `1e20`, `1.0`, `-0.0` and a long mantissa; record the differing spellings. *Acceptance:* the probe
  names each surface (stdout compact, jsonl, stderr, legacy `req`) and records `byte` or `semantic`
  with the failing condition; no `byte` claim survives without a matching corpus row
  (`PARITY.md` §2.2). *RFR-31.* `tdd-rust-writer`.
- **RT05 [DOC]** Spike: `gui_xpaths.json` provenance. Read the pinned asset (368,674 bytes, 3,419
  entries) and the saltrouter repository metadata; record its origin, licence signals and the two
  options (bundle with `include_bytes!`, or named exclusion with a typed "catalog unavailable"
  error). *Acceptance:* `docs/spikes/05-xpaths-provenance.md` records the evidence and a
  recommendation; if unresolved, it opens the exact `BLOCKING:` with the decision needed
  (`source-inventory.md:98-100`, `DESIGN.md` §12.5). *RFR-51.* `senior-software-developer`.
- **RT06 [TEST]** Spike: reboot dry-run shape. Serialize the CLI oracle's `system reboot --dry-run`
  and `rpc reboot --dry-run` outputs and compare them with the envelope the design expects. *Acceptance:*
  the probe records the exact action (`method: reboot`, `xpath: Device`, `parameters.source: GUI`),
  the `{dry_run:true,actions:[…]}` wrapper, and proves the capture sent nothing; no live modem
  connection is made (`cli.py:1619-1625`, `cli.py:129-133`). *RFR-7.* `tdd-rust-writer`.
- **RT07 [TEST]** Spike: fixture manifest and capture harness. Compute SHA-256 for the 11 committed
  fixtures, draft `fixtures/python-sagemcom-api/manifest.json` and `scripts/fixtures-verify.sh`, and
  rehearse the agent-safe capture list (`login`, `getValue`, `wan`, dry-run reboot) with a redaction
  checklist. *Acceptance:* the script re-computes every hash offline and exits 0; the checklist
  names the exempt write-only sentinels and the redaction regex; no real credential appears in the
  probe. *RFR-72.* `shell-code-writer`.

#### RE0.P1 — Walking skeleton

- **RT08 [INFRA]** Virtual-root workspace and three crate manifests. Create the root `Cargo.toml`
  (`resolver = "3"`, members `crates/*`, workspace package/dependencies per `DESIGN.md` §2) and the
  three member manifests with `publish = false` on the API crate; add `lib.rs`/`main.rs` stubs with
  `#![forbid(unsafe_code)]`. *Acceptance:* `cargo metadata` lists exactly three members; each
  member inherits `edition.workspace = true`; the API crate has no CLI/daemon dependency
  (`CODE_STRUCTURE.md`, ADR-001). *RFR-0.* `config-writer`.
- **RT09 [INFRA]** Quality configuration files. Add `rust-toolchain.toml`, `rustfmt.toml`,
  `clippy.toml`, `deny.toml`, `.config/nextest.toml` and the `[workspace.lints]` table; wire
  `cargo deny`, `cargo machete` and the `unsafe_code`/`unwrap_used` lints. *Acceptance:* `cargo fmt
  --check`, `cargo clippy -- -D warnings`, `cargo deny check`, `cargo machete` and `cargo nextest
  list` each exit 0 on the stubs. *RFR-0.* `config-writer`.
- **RT10 [INFRA]** CI gate skeleton. Add `.github/workflows/gate.yml` with `fmt → clippy → rustdoc →
  nextest → coverage` and one `if: always()` aggregator job; pin the runner labels to the project's
  Linux runner, never `ubuntu-latest`. *Acceptance:* a deliberately broken test fails the gate; a
  skipped heavy job fails the aggregator; no trigger-level `paths:` filter exists
  (`CI-AND-RELEASE.md` contract). *RFR-73.* `config-writer`.
- **RT11 [PORT]** `Transport` trait and `ReqwestTransport`. Implement the boxed-future trait, the
  `HttpRequest`/`HttpResponse` types, form encoding of `req=<json>`, the 15 s total timeout, redirects
  off, rustls TLS and the `Python_Sagemcom` user agent. *Acceptance:* a `wiremock`/fake-server test
  asserts the method, URL and form field; a body of non-UTF-8 bytes survives to the decoder; no
  `async-trait` is used (`DESIGN.md` §3.2–§3.3; `client.py:299-310`). *RFR-14.* `tdd-rust-writer`.
- **RT11A [PORT]** TLS settings in the one configuration. Add `connection.ca_cert` (extra PEM trust
  anchor) and `connection.verify_tls` (certificate verification) to the schema and plumb the resolved
  values into `ReqwestTransport`. *Acceptance:* a unit test proves each key round-trips through
  `config set`/`config get`; an unreadable PEM is a configuration error that names the key; neither
  setting changes the rendered stdout bytes (`DESIGN.md` §3.2, §12.1, §12.6). *RFR-38.*
  `tdd-rust-writer`.
- **RT12 [PORT]** SHA512 digest and envelope serializer. Implement `sha512(password)`,
  `sha512(user:nonce:pass_hash)` and `sha512(credential:request_id:cnonce:JSON:/cgi/json-req)` plus
  the `Envelope`/`WireAction` serializers with `session-id`/`auth-key` renames and compact output.
  *Acceptance:* a golden test compares the decoded `req` JSON to the oracle shape; the digest hex
  matches a `hashlib` vector; action ids are assigned at send (`client.py:172-197,297-310`). *RFR-12,
  RFR-14.* `tdd-rust-writer`.
- **RT13 [PORT]** Minimal `Client`: `login`, `logout` and `get_value_by_xpath`. Wire the envelope,
  send via `Transport`, decode the reply, return the single-key value, and set the session id/nonce;
  `logout` sends the legacy `logOut` action and leaves `session_id=-1`, `nonce=""`,
  `request_id=-1`. *Acceptance:* a unit test replays `login_success`, `xpath_value` and
  `api_logout_legacy`; a 401 reply maps to `Authentication`; `login` sends one `logIn` action with
  `priority: true` (`client.py:555-642,575-585`). *RFR-1, RFR-3.* `tdd-rust-writer`.
- **RT14 [TEST]** Fake-modem harness. Implement an `axum` server on `127.0.0.1:0` that parses the
  form, decodes `req`, dispatches on the first action method, returns a named fixture and records
  the request; add configurable failure modes (refused, timeout, 500, invalid JSON, non-UTF-8).
  *Acceptance:* the harness is usable from `tokio::test`; it binds only loopback; it records method,
  xpath and action count; no test opens a non-loopback socket (`DESIGN.md` §15.6). *RFR-0.*
  `tdd-rust-writer`.
- **RT15 [PORT]** CLI root and the one configuration. Build the `clap` derive root with `--host`,
  `--user`, `--password`, `--config`, `-o` and a `get` subcommand; resolve the file from `--config`,
  then `$XDG_CONFIG_HOME/sagemcom/config.toml`, then `$HOME/.config/sagemcom/config.toml`, and apply
  the three flags as per-run overrides. *Acceptance:* `sagemcom --help` and `sagemcom get --help`
  exit 0; a path/override test passes; a missing file, loose mode or empty required key exits 8; the
  flags never write the file (`crates/sagemcom-config/src/schema.rs`;
  `crates/sagemcom-cli/src/config.rs`). *RFR-36, RFR-38.* `tdd-rust-writer`.
- **RT16 [PORT]** Minimal output and exit mapping. Render compact JSON plus one newline on stdout,
  the ASCII-escaped `{"error":{…}}` envelope on stderr, and map `Authentication` → 3, transport → 5,
  clap usage → 2. *Acceptance:* a golden test asserts stdout bytes and stderr bytes separately; a
  non-ASCII value proves stdout UTF-8 and stderr ASCII; exit codes are asserted with `assert_cmd`
  (`output.py:95-142`, `cli.py:37`). *RFR-31, RFR-32, RFR-35.* `tdd-rust-writer`.
- **RT17 [TEST]** Walking-skeleton end-to-end test. Drive `sagemcom get
  Device/DeviceInfo/SerialNumber` against RT14's fake modem over the real transport; assert the
  JSON body, the trailing newline, exit 0, and the recorded request (one `logIn`, one `getValue`,
  SHA512 digest). *Acceptance:* the test is in the gate and named `walking_skeleton_get_roundtrip`;
  it makes no non-loopback connection; it fails if the envelope or digest drifts. *RFR-3, RFR-31.*
  `tdd-rust-writer`.

#### RE0.P2 — Operator-gated live read baseline

- **RT18 [TEST]** Operator live-read harness. Write `scripts/capture/live-read.sh` that logs in
  (SHA512) through the configured `config.toml`, reads one non-secret XPath, reads the WAN reply, and
  writes a redacted transcript with pin/date/firmware fields; it never prints the password or auth
  key, and `SAGEMCOM_PASSWORD`/`SAGEMCOM_PW` are optional redaction inputs, not a setting.
  *Acceptance:* `--help` and a `--dry-run` mode exit 0 without network; the operator runs the live
  mode and commits the redacted transcript; no agent runs the live mode (`PARITY.md` §5.4–§5.7).
  *RFR-1, RFR-3.* `shell-code-writer`.
- **RT19 [DOC]** Walking-skeleton record and build instructions. Write `docs/spikes/walking-skeleton.md`
  (what ran, what was observed, which layers the slice crossed) and replace the README build section
  with the exact `cargo` commands and the fake-modem test command. *Acceptance:* a fresh checkout can
  follow the README to a green `cargo nextest run`; the record names the test and the coverage
  numbers actually observed. *RFR-74.* `senior-software-developer`.

---

### RE1 — A caller's request is authenticated, serialized and error-mapped exactly as the oracle does

#### RE1.P1 — Request pipeline

- **RT20 [PORT]** Error taxonomy and request-level map. Define `ApiError` with the oracle's variants
  and `is_unauthorized()`; map `XMO_AUTHENTICATION_ERR`, `XMO_ACCESS_RESTRICTION_ERR`,
  `XMO_MAX_SESSION_COUNT_ERR`, `XMO_LOGIN_RETRY_ERR` and the fallback; handle
  `XMO_INVALID_SESSION_ERR` by resetting id/nonce/request-id before raising. *Acceptance:* each
  description maps to its exact variant in a table test; `Authentication.is_unauthorized()` is true;
  a poisoned lock becomes `Protocol`, not a panic (`action_error_exception_handler.py:48-52`;
  `client.py:279-283`; `exceptions.py:30`). *RFR-22, RFR-24, RFR-27.* `tdd-rust-writer`.
- **RT21 [PORT]** Action-level error map and suppression. Map `XMO_NON_WRITABLE_PARAMETER_ERR`,
  `XMO_INVALID_PATH_ERR` and `XMO_UNKNOWN_PATH_ERR` only when the request description is
  `XMO_REQUEST_ACTION_ERR`; apply `ignore_unknown_paths` to the two path errors only. *Acceptance:* a
  mixed-error fixture produces one `UnknownPath` suppressed and one `NonWritableParameter` raised;
  a non-path action error is never suppressed (`action_error_exception_handler.py:50-66`). *RFR-23,
  RFR-26.* `tdd-rust-writer`.
- **RT22 [PORT]** Status mapping and lossy decode. Map legacy 400 → `BadRequest`, 404 →
  `UnsupportedHost`, other non-200 → `Unknown`; map REST 401/403/404/400; decode a non-UTF-8 body
  with `from_utf8_lossy`. *Acceptance:* a status-table test asserts each variant; a body with an
  invalid UTF-8 byte decodes without panic and keeps the replacement character
  (`client.py:254-274,385-402`). *RFR-25.* `tdd-rust-writer`.
- **RT23 [PORT]** Session state machine. Implement `Session { id, nonce, request_id, mode, cookies }`
  with `0` before login, `-1` after legacy logout, empty nonce before login, and the reset on
  invalid session; ensure a REST session carries cookies and a legacy session does not. *Acceptance:*
  state-transition tests cover login, logout, invalid-session reset and REST login; no field is
  public mutable (`DESIGN.md` §7; `client.py:97,583`). *RFR-17, RFR-24.* `tdd-rust-writer`.
- **RT24 [PORT]** Request-id and cnonce policy plus saltrouter compatibility. Implement the python
  ranges (`request_id` from 0, `cnonce` 0..=499999) and the saltrouter mode (`cnonce`
  0..=UINT_MAX, request-id wrap to 1, `persistent: "true"`, `priority: false`). *Acceptance:*
  boundary tests cover 0, 499999, UINT_MAX and the wrap; the compatibility flag switches all three
  behaviours together; no range is hard-coded outside `auth.rs` (`client.py:151-157,294-305`;
  `sr_client.py:191-198`; `DESIGN.md` §4.4). *RFR-15, RFR-16.* `tdd-rust-writer`.

#### RE1.P2 — Policy and session resilience

- **RT25 [PORT]** Three-way retry policy. Implement `Full` (5 attempts on connector/OS/server
  disconnected), `ConnectorOnly` (5 attempts, connector only) and `None` (1 attempt) with the
  oracle's exponential delays; no jitter. *Acceptance:* a table test counts attempts per policy; a
  `ServerDisconnected` after send is not retried under `ConnectorOnly`; the delays are injected by a
  clock trait so the test is instant (`client.py:232-251`; `DESIGN.md` §8). *RFR-18.*
  `tdd-rust-writer`.
- **RT26 [PORT]** Auth/session re-login layer. On `Authentication`, `LoginRetry`, `LoginTimeout` or
  `InvalidSession`, re-login once and retry the call, wrapping the transport policy; a second failure
  propagates. *Acceptance:* tests prove one re-login + one retry, then failure; a successful call
  makes zero re-logins; the layer never retries a reboot twice (`client.py:653-663`). *RFR-17,
  RFR-18.* `tdd-rust-writer`.
- **RT27 [TEST]** Request-pipeline contract suite. Assemble the envelope, session, retry and error
  tests into one named suite in the gate; include a decoded-`req` golden with non-ASCII and a
  `session-id` integer check. *Acceptance:* the suite fails on a deliberate rename of `auth-key` or
  `session-id`; it asserts the exact compact JSON with no spaces; it is not `#[ignore]`d and not
  feature-gated (`PARITY.md` §2.2-§2.3). *RFR-14, RFR-15, RFR-16, RFR-17, RFR-18.*
  `tdd-rust-writer`.

---

### RE2 — An operator can log in against every firmware auth model and against REST

#### RE2.P1 — Four-method auth

- **RT28 [PORT]** MD5 and MD5_NONCE digest families. Implement both formulas, including the hard-coded
  `0` field and the shared `_current_nonce`; MD5_NONCE must use the envelope cnonce, not a fresh
  value. *Acceptance:* golden vectors from `hashlib` match both; a test proves MD5_NONCE never takes
  the unused UINT_MAX branch; the digest is lowercase hex (`client.py:159-197`; `enums.py:10-13`).
  *RFR-10, RFR-11.* `tdd-rust-writer`.
- **RT29 [PORT]** NONE passthrough and method dispatch. Implement `NONE` returning the composed input
  unchanged and a single dispatch over the four methods used by the envelope builder. *Acceptance:*
  a NONE vector equals the literal input; dispatch selects each method once; an unknown method is a
  typed error, never a panic (`client.py:189`; `enums.py:10-13`). *RFR-13.* `tdd-rust-writer`.
- **RT30 [PORT]** Encryption-method probe. Implement MD5 → MD5_NONCE → SHA512, skip NONE, stop on
  `LoginRetry` (extending a lockout is harmful), and reset the session after success; REST returns
  NONE. *Acceptance:* probe-order and lockout tests name each call; a successful probe leaves
  `session_id=0, nonce="", request_id=-1`; a `LoginRetry` stops immediately
  (`client.py:594-640`; `PT test_encryption_method.py:11,23`). *RFR-2.* `tdd-rust-writer`.
- **RT31 [TEST]** Auth golden-vector and probe suite. Generate the four methods' vectors from Python
  `hashlib` in a checked-in script, assert them in Rust, and add the two probe-order tests. *Acceptance:*
  the suite is in the gate; changing one byte of a password changes every digest; the vector file
  records the Python command that produced it; no live modem is used. *RFR-2, RFR-10, RFR-11, RFR-12,
  RFR-13.* `tdd-rust-writer`.

#### RE2.P2 — REST and AUTO

- **RT32 [PORT]** REST login/logout and explicit cookie map. Post form `login`/`password` to
  `/api/v1/login`, absorb `Set-Cookie` even on an IP literal in REST mode, replay it, and clear it on
  logout; legacy mode rejects the same header. *Acceptance:* a fake-modem test asserts the cookie is
  accepted in REST and rejected in legacy; a 204 returns `None`; a non-JSON 200 returns text
  (`client.py:100-127,404-411,575-578`; `DESIGN.md` §4.3). *RFR-19, RFR-20.* `tdd-rust-writer`.
- **RT33 [PORT]** `ApiMode::AUTO` fallback. Try legacy first; fall back to REST only on
  `UnsupportedHost` or `Unknown`/`BadRequest` whose text contains "service unavailable" or `<html`;
  restore legacy state if REST also fails. *Acceptance:* four branch tests (fallback, no-fallback,
  REST-fail-restore, legacy-success); no fallback on an authentication error; `active_api_mode` is
  observable (`client.py:544-573`; `DESIGN.md` §7). *RFR-21.* `tdd-rust-writer`.
- **RT34 [TEST]** REST and AUTO contract suite. Extend the fake modem with all six REST endpoints and
  a configurable `Set-Cookie`; assert each endpoint, the cookie path, and the AUTO branches.
  *Acceptance:* the suite passes without hardware; a REST 401/404/400 asserts the mapped error; the
  REST `BLOCKING` status is recorded in `PARITY.md`, not silently upgraded. *RFR-19, RFR-20,
  RFR-21.* `tdd-rust-writer`.

---

### RE3 — An operator can read and write modem values as typed models

#### RE3.P1 — Value reads and writes

- **RT35 [PORT]** `get_value_by_xpath` with encoding. Send one `getValue` (id 0) with the xpath
  percent-encoded using the oracle safe set (`/=[]'@"` plus `_.-~`), decode the reply and unwrap the
  single-key shape. *Acceptance:* the encoding test asserts every reserved byte; the value fixture
  replays byte-for-byte; a multi-match predicate is left to RT55's unwrap rule (`client.py:642,678`;
  `PT test_client_basic.py:285`). *RFR-3.* `tdd-rust-writer`.
- **RT36 [PORT]** `get_values_by_xpaths`. Emit one `getValue` per entry with ids in input-map order;
  suppress unknown-path errors per action. The API takes an ordered `(key, xpath)` pair slice, so
  unequal lengths are unrepresentable; the oracle's `zip(strict=True)` is dead because both
  iterables have equal length. *Acceptance:* a mixed-error fixture returns the good values and the
  suppressed ones; action ids follow insertion order; a suppressed key is `null`
  (`client.py:664-686`). *RFR-3, RFR-26.* `tdd-rust-writer`.
- **RT37 [PORT]** `set_value_by_xpath` and `set_values_by_xpaths`. Emit `setValue` with
  `parameters.value = str(value)` (Python `str` semantics for bool/int/float), one action per entry
  in input order. *Acceptance:* a test asserts `True` → `"True"`, `1.0` → `"1.0"` and an int's exact
  spelling; the float spelling is checked against the RT04 corpus before claiming byte
  (`client.py:690-726`). *RFR-4.* `tdd-rust-writer`.
- **RT38 [TEST]** Value-method suite. Combine the four value methods with the committed xpath fixtures
  and a URL-encoding assertion; include a `--dry-run`-shaped request comparison. *Acceptance:* the
  suite is in the gate and asserts the decoded `req` value; every §3.1 value row has a named test;
  no test writes to a live modem. *RFR-3, RFR-4.* `tdd-rust-writer`.

#### RE3.P2 — Models and typed reads

- **RT39 [PORT]** Decamelize walker. Implement the pure `CamelCase → snake_case` walker, keeping
  already-snake keys unchanged and never producing an empty key; pin the four acronym outputs from
  RT03. *Acceptance:* a property test never panics; a fixture test maps every key; the acronym test
  asserts the pinned names or records the dropped field (`client.py:220-230`; `DESIGN.md` §5.1).
  *RFR-28.* `tdd-rust-writer`.
- **RT40 [PORT]** `Device` and `DeviceInfo` models. Define the 37 fields as `Option<T>`, derive
  snake_case deserialization, compute `id = phys_address.upper()` and `name = user_host_name or
  host_name`, and keep unknown keys ignored (no `deny_unknown_fields`). *Acceptance:* both fixtures
  parse; an unknown key does not fail; the derived fields are asserted; a missing `DeviceInfo.mac_address`
  is an error (`models.py:11-127`). *RFR-28.* `tdd-rust-writer`.
- **RT41 [PORT]** `PortMapping`, `SpeedTestResult` and RD-1. Define the models, parse the
  comma-separated speed-test history, format the local-time timestamp with a pinned `TZ`, and fix
  `block_traffic` to parse `"true"/"false"` explicitly. *Acceptance:* RD-1's regression test asserts
  `"false"` → `false`; an empty history is `[]`; `RemoteHost` is not a field; the fixture is labelled
  `oracle: false` (`models.py:132-190`; `RD-1`). *RFR-29.* `tdd-rust-writer`.
- **RT42 [PORT]** `get_device_info` with per-leaf fallback. Read the aggregate `Device/DeviceInfo`;
  on unknown aggregate, fetch leaves individually; require `mac_address`; support the REST
  `/api/v1/device` branch. *Acceptance:* the fallback fixture parses; a missing MAC fails; the
  aggregate path leaves the nested `software_version` untouched while the fallback decamelizes the
  top-level value, and the two tests assert different `software_version` values
  (`client/tests.rs:1294,1377`); REST is exercised with the fake modem
  (`client.py:743-752`; `PT test_client_basic.py:1108,1255`). *RFR-5.* `tdd-rust-writer`.
- **RT43 [PORT]** `get_hosts` and `get_port_mappings`. Parse `Device/Hosts/Hosts` including
  `capability-flags.interface`, apply active-only filtering, and parse `Device/NAT/PortMappings`.
  *Acceptance:* the hosts fixture parses; the active filter drops inactive rows; port mappings parse
  the synthesized fixture; a missing `uid`/`enable` fails (`client.py:805-864`;
  `models.py:132-167`). *RFR-5.* `tdd-rust-writer`.
- **RT44 [PORT]** REST typed parsers for device, home and hosts. Map the REST payload fields
  explicitly (no decamelize); `/api/v1/home` then `/api/v1/hosts` fallback for hosts; a 204 yields an
  empty result where the oracle does. *Acceptance:* each parser has a fake-modem test; field mapping
  is explicit, not a blanket rename; the REST rows stay `unverified` until hardware evidence. *RFR-5,
  RFR-19.* `tdd-rust-writer`.
- **RT45 [TEST]** Model suite. Golden-parse the committed fixtures, the synthesized PortMapping and
  SpeedTestResult fixtures, and the REST payloads; assert unknown-key drop, derived fields and the
  required-field failures. *Acceptance:* every §3.4 row has a named test; the suite fails on a renamed
  serde field; synthesized fixtures carry `oracle: false` in the manifest. *RFR-28, RFR-29, RFR-5.*
  `tdd-rust-writer`.

---

### RE4 — An operator can download logs, read WAN state, and run the reboot/speed-test actions

#### RE4.P1 — Non-idempotent actions (reboot, speed test)

- **RT46 [PORT]** `reboot` legacy and REST. Implement the legacy `reboot` action on `Device` with
  `parameters: {"source":"GUI"}` and `ConnectorOnly`; implement REST `POST /api/v1/device/reboot`;
  never retry after a disconnect. *Acceptance:* a mocked transport asserts one action with the exact
  shape; a simulated `ServerDisconnected` after send yields zero retries; REST posts the right path
  (`client.py:882-895,241-251`). *RFR-7.* `tdd-rust-writer`.
- **RT47 [TEST]** Reboot contract tests, all mocked. Add `api_reboot_action`, `api_reboot_connector_only`
  and `api_reboot_rest`; assert exactly one send and no live socket. *Acceptance:* every test uses a
  mock/fake transport; the suite fails if a retry is added after send; no test contains a real host
  (`PARITY.md` §3.1). *RFR-7.* `tdd-rust-writer`.
- **RT48 [PORT]** Speed test and results. Implement `run_speed_test(block_traffic)` as
  `speedTestClient` on `Device/IP/Diagnostics/SpeedTest` with `{"BlockTraffic": bool}` and
  `ConnectorOnly`; parse `speed_test.history` into `SpeedTestResult` rows. *Acceptance:* the action
  test asserts the boolean parameter and no retry after send; an empty history is `[]`; RD-1 applies
  (`client.py:899-925`; `models.py:171-190`). *RFR-8, RFR-29.* `tdd-rust-writer`.

#### RE4.P2 — Logs and WAN status

- **RT49 [PORT]** `get_logs` two-step GET. Send `getVendorLogDownloadURI`, then perform a separate
  unauthenticated, non-retried GET of the returned URI; return the text. *Acceptance:* a fake modem
  proves two requests and that the second has no envelope/auth header; a non-200 second GET is
  surfaced as the oracle does, not swallowed (`client.py:866-880`). *RFR-6.* `tdd-rust-writer`.
- **RT50 [PORT]** `get_wan_status` and `WanStatus`. Read `Device/IP/Interfaces/Interface[Alias="IP_DATA"]`,
  map `status`, `ifname`, `last_change_secs`, IPv4/IPv6 lists, prefixes and stats; unknown leaves stay
  absent. *Acceptance:* a captured/synthesized `IP_DATA` reply parses; an unknown leaf yields
  `None`, not a default; the xpath set is the one recorded by the WanStatus `BLOCKING` decision
  (`cli.py:880-917`; `DESIGN.md` §5.2). *RFR-9, RFR-30.* `tdd-rust-writer`.
- **RT51 [TEST]** Logs/WAN/speed-test suite. Add the logs two-GET test, the WAN fixture test and the
  speed-test result tests; label every synthesized fixture `oracle: false`. *Acceptance:* the three
  rows have named in-gate tests; the logs test asserts redaction of any captured text; the WAN test
  never opens a live connection. *RFR-6, RFR-8, RFR-9, RFR-30.* `tdd-rust-writer`.
- **RT52 [DOC]** Operator reboot-acceptance procedure. Write the pre/post script and checklist for the
  live reboot (uptime/`reboot_count`, WAN up, internet probe, ~5-minute return window) and mark it
  operator-only; it must refuse to run when `AGENT=1`, when `CI=1`, or without an explicit
  `--i-am-the-operator` flag. *Acceptance:* `--help`/`--dry-run` exit 0 and send nothing; the
  `AGENT=1`/`CI=1` refusals exit non-zero; the doc is linked from `PARITY.md` §5.4–§5.7; no agent
  task invokes the live mode (`AGENTS.md`; ADR-009). *RFR-7.* `shell-code-writer`.

---

### RE5 — A caller can issue any raw XMO action and use the library as a documented Rust API

#### RE5.P1 — Action primitive

- **RT53 [PORT]** Action builders. Implement `Action::{GetValue, SetValue, AddChild, DeleteChild, Rpc,
  Login, Logout}` and their wire serializers with declaration order preserved and optional fields
  omitted. *Acceptance:* a golden test compares each builder's JSON to the oracle shape; `logOut`
  has no xpath; `addChild` carries the optional `uid`; field order is insertion order
  (`sr_client.py:88-96,203`). *RFR-60.* `tdd-rust-writer`.
- **RT54 [PORT]** Batch request and positional outcomes. Send multiple actions in one envelope, assign
  ids at send in order, and return `ActionOutcome` per position with `ok`, `value`, `parameters`,
  `error`; a request-level error aborts the batch, an action-level error leaves the others.
  *Acceptance:* a three-action mixed test asserts positions 0/1/2 and the request-level abort;
  the outcome order matches input order (`sr_client.py:245-283`). *RFR-61.* `tdd-rust-writer`.
- **RT55 [PORT]** Value unwrapping, multi-node and capability. Unwrap a single-key `{Leaf: value}`;
  return a list for a multi-node predicate; pass through `capability` when the reply carries it.
  *Acceptance:* one-value → scalar, many → list, multi-key dict unchanged; capability is visible on
  the outcome (`sr_client.py:285-294`; `DESIGN.md` §9). *RFR-62.* `tdd-rust-writer`.
- **RT56 [PORT]** `parse_json` and `get_many`. Implement strict JSON parse with one retry after
  removing trailing commas; implement `get_many` in chunks of 90 with `raise_on_error=false` default
  and a per-key failure marker. *Acceptance:* a trailing-comma vector parses; a 91-key map makes two
  requests with sizes 90/1; a failed key is recorded, not fatal (`sr_client.py` parse/get_many rows;
  §4.5). *RFR-63, RFR-65.* `tdd-rust-writer`.
- **RT57 [PORT]** `rpc` primitive and reboot parameter override. Implement one arbitrary action from
  `(xpath, method, parameters)`; in the CLI command layer (not the generic primitive) force
  `{"source":"GUI"}` for `reboot`. *Acceptance:* a generic `rpc` keeps caller parameters; the CLI
  reboot path overrides them in RE8; a dry-run serializes without sending (`sr_client.py:328-331`).
  The §4.5 `rpc` row stays `unverified` until RE8's `cmd_rpc` lands. *RFR-64.* `tdd-rust-writer`.

#### RE5.P2 — Public surface

- **RT58 [PORT]** Public surface, rustdoc and Debug redaction. Curate `lib.rs` exports, document every
  public item, add the crate-level example as a network-free doctest, and implement `Debug` redaction
  for `ClientConfig`/`Session`/`EnvelopeBody`. *Acceptance:* `RUSTDOCFLAGS="-D warnings" cargo doc
  --workspace --no-deps --locked` passes; the doctest runs in the gate; `Debug` prints `<redacted>`
  for password/auth key/session; no public item
  is undocumented (`DESIGN.md` §14). *RFR-0.* `tdd-rust-writer`.
- **RT59 [TEST]** Raw-action contract suite. Combine builders, batch results, unwrap, parse and RPC
  into one named suite, including the dry-run shape and a no-send assertion. *Acceptance:* every
  §4.5 row has a named test; the suite fails on a reordered action object; no live modem is used.
  *RFR-60, RFR-61, RFR-62, RFR-63, RFR-64, RFR-65.* `tdd-rust-writer`.

---

### RE6 — An operator can run `sagemcom` and get the oracle's JSON, errors and exit codes

**Implementation note (2026-12-07):** RT60–RT66 are green. The ten group variants are registered as
scaffold enums with no leaves yet (RE7 adds the read leaves, RE8 the write leaves); `login` and
`logout` run against the fake modem; the session cache is legacy-only, and the daemon never reads it.

#### RE6.P1 — CLI root and config

- **RT60 [PORT]** clap root, groups and global flags. Register the root, the 10 groups (from
  `host` to `system`) and the global flags accepted before and after the subcommand; each read leaf
  is registered by its RE7 task and each write leaf by its RE8 task. *Acceptance:* `sagemcom --help`
  and `sagemcom <group> --help` exit 0 for all 10 groups; a flag placed after a subcommand parses;
  no stub leaf exists and no command is invented (`cli.py:59-97`; `DESIGN.md` §12.1). *RFR-38.*
  `tdd-rust-writer`.
- **RT61 [PORT]** Config resolution. Implement the one `config.toml`: `--config`, then
  `$XDG_CONFIG_HOME/sagemcom/config.toml`, then `$HOME/.config/sagemcom/config.toml`; apply
  `--host`/`--user`/`--password` as per-run overrides; no environment variable sets a setting.
  *Acceptance:* the path and override tests pass; `--output` is not written; a missing file, loose
  mode, unknown key, newer `schema_version` or empty required key exits 8 (`crates/sagemcom-config/src/schema.rs`;
  `crates/sagemcom-cli/src/config.rs`). *RFR-36.* `tdd-rust-writer`.

#### RE6.P2 — Output, errors, cache, session commands

- **RT62 [PORT]** Output pipeline. Implement redact → filter → limit → project → render with five
  formats; the redaction regex and exempt sentinels; the filter operators and AND semantics; list-only
  limit; dotted-path projection. *Acceptance:* a table test covers each stage and its order;
  `--show-secrets` bypasses only redaction; an empty render writes nothing (`output.py:8-21,95-161`;
  `DESIGN.md` §12.2). *RFR-31, RFR-33, RFR-34.* `tdd-rust-writer`.
- **RT63 [PORT]** Error envelope and exit codes. Emit `{"error":{"type","message",…}}` compact and
  ASCII-escaped to stderr; map the error taxonomy to 3/4/5, clap to 2, confirmation to 6, not-found
  to 7. *Acceptance:* a table test asserts every mapping; a non-ASCII message is escaped on stderr;
  stdout stays UTF-8; code 1 stays defined and unwired (`output.py:141-142`; `cli.py:37`;
  `DESIGN.md` §12.3). *RFR-32, RFR-35.* `tdd-rust-writer`.
- **RT64 [PORT]** Session cache. Implement the XDG path, keyed-HMAC file name (RD-2), 32-byte key at
  0600 created once, atomic write with mode 0600, delete on logout/auth error, no TTL and no locking.
  *Acceptance:* the cache test asserts the 16-hex name, mode 0600 and a re-read after restart; a
  missing key disables the cache with a warning, never fails the command; the daemon never reads it
  (`sr_client.py:118-182`; ADR-010). *RFR-37.* `tdd-rust-writer`.
- **RT65 [TEST]** Output/exit/config/cache parity suite. Golden tests for all five formats, the stderr
  envelope, the four-layer config precedence, and the cache; include a non-ASCII value and a float
  from the RT04 corpus. *Acceptance:* every §4.4 row has a named test; byte claims are marked per
  RT04; no test depends on the host locale (`TZ` pinned). *RFR-31, RFR-32, RFR-33, RFR-34, RFR-35,
  RFR-36, RFR-37.* `tdd-rust-writer`.
- **RT66 [PORT]** `login` and `logout` commands. Implement `login` → `{ok,host,user,session_id}` plus
  cache write, and `logout` → `{ok:true}` plus cache clear. *Acceptance:* both run against the fake
  modem; `login` output is byte-compared; a failed login exits 3 and writes no cache
  (`cli.py:468-484`). *RFR-54.* `tdd-rust-writer`.

---

### RE7 — An operator can read the modem's configuration across the read half of the command surface

#### RE7.P1 — Overview and service reads

- **RT67 [PORT]** `status` and `info`. Compose the status summary (device, uptime, WAN, fiber, Wi-Fi,
  clients, CPU/memory) and `info [--processes]` (scalars plus memory/CPU/temperatures/processes) from
  typed/raw reads. *Acceptance:* both commands produce oracle-shaped JSON against the fake modem; an
  absent section is omitted, not invented; `--processes` is the only extra call (`cli.py:515-589`).
  *RFR-55.* `tdd-rust-writer`.
- **RT68 [PORT]** `hosts`. Return compact rows or raw host objects; active-only by default, `-a` for
  all; fields match the oracle's host row. *Acceptance:* active filtering and the field set are
  asserted; `--raw` returns the full objects; a host with a missing name still renders
  (`cli.py:591-615`). *RFR-56.* `tdd-rust-writer`.
- **RT69 [PORT]** `wan`, `fiber`, `lan`. Implement the WAN summary from `get_wan_status`, the fiber
  optical fields, and the LAN/DHCP-pool fields. *Acceptance:* `wan` reuses the typed method (no
  duplicate parse); each command has a fake-modem test; an absent optical module yields an empty
  object, not a panic (`cli.py:880-999`). *RFR-57.* `tdd-rust-writer`.
- **RT70 [PORT]** `dns`, `time`, `voice`, `usb` and read `leds`. Implement the scalar/nested reads and
  the read form of `leds` (`{power_saving, mode}`). *Acceptance:* each command has a test; `leds`
  without a mode sends no write action; an arbitrary nested payload passes through without a schema
  (`cli.py:1337-1493`). *RFR-58, RFR-59.* `tdd-rust-writer`.

#### RE7.P2 — Group reads

- **RT71 [PORT]** `host` read leaves. Implement `host show IDENT`; resolve an ID as uid, MAC, IP,
  friendly name or host name, preferring active. *Acceptance:* resolution precedence is asserted for
  all five forms; a miss exits 7; `show` returns the full object (`cli.py:617-640`).
  *RFR-41.* `tdd-rust-writer`.
- **RT72 [PORT]** `wifi` read leaves. Implement `list`, `show`, `radios`, `clients`, `neighbors`;
  join SSID/AP/radio/security/channel/clients into rows; `clients -a` includes inactive. *Acceptance:*
  each leaf has a test; the join produces the oracle field names; a missing radio is omitted
  (`cli.py:709-880`). *RFR-42.* `tdd-rust-writer`.
- **RT73 [PORT]** `dhcp` and `portfw` read leaves. Implement `dhcp leases [-a]`,
  `dhcp reservations`, `portfw list [-a]` over their aliases. *Acceptance:* lease rows and port-map
  rows match the oracle fields; inactive filtering is tested; the pool alias is resolved once
  (`cli.py:959-1143`). *RFR-43, RFR-44.* `tdd-rust-writer`.
- **RT74 [PORT]** `dmz`, `firewall`, `ddns`, `upnp` read leaves. Implement `dmz show`,
  `firewall show`, `ddns show`, `upnp show` with their documented shapes. *Acceptance:* four tests
  assert `{enabled,status,ip,mac}`, the firewall levels, `{clients[],services[]}` and
  `{enabled,igd,mappings[]}`; no write is sent (`cli.py:1237-1460`). *RFR-45, RFR-46, RFR-47,
  RFR-48.* `tdd-rust-writer`.
- **RT75 [PORT]** `diag` read leaves and `system logs/accounts`. Implement `diag arp`,
  `diag speedtest-results` and `system logs/accounts`; `logs --save` writes the downloaded text.
  *Acceptance:* each returns the oracle shape; `logs --tail` limits rows; `accounts` returns
  name/write/read-only lists (`cli.py:1504-1681`). `diag dhcp-servers` is a write
  (`run_write([action("DhcpServerList", "Device", {})])`, `cli.py:1576-1581`), owned by RT86.
  *RFR-49, RFR-50.* `tdd-rust-writer`.

#### RE7.P3 — Raw reads and self-introspection

- **RT76 [PORT]** `get`, `tree`, `describe`. Implement scalar vs multi-value `get`, shape-only `tree
  -d N`, and `describe` (value/type/writable/kind/enum/min/max/pattern/default). *Acceptance:* each has
  a test; a multi-match predicate returns a list; `tree` never dumps values (`cli.py:319-374`;
  `output.py:145-161`). *RFR-52.* `tdd-rust-writer`.
- **RT77 [PORT]** `commands` and `paths`. Walk the clap tree for `commands`; search the catalog for
  `paths` with case-insensitive AND terms; if RT05 excludes the asset, return the typed "catalog
  unavailable" error. *Acceptance:* `commands` lists every registered node with args/options/help;
  `paths` filters correctly; the exclusion path is tested and exits non-zero without a panic
  (`cli.py:267-300`; `DESIGN.md` §12.5). *RFR-51.* `tdd-rust-writer`.
- **RT78 [TEST]** Top-level read parity suite. Synthesize the missing cases for the 23 top-level
  leaves (the oracle tests only six) and run them against the fake modem. *Acceptance:* every
  top-level read leaf in §4.2 has a named test; the `[C]`-marked rows use a captured/synthesized
  fixture, not a hand-written guess; no test is `#[ignore]`d. *RFR-51, RFR-52, RFR-55, RFR-56,
  RFR-57, RFR-58, RFR-59.* `tdd-rust-writer`.
- **RT79 [TEST]** Group read parity suite. Synthesize cases for every read leaf in §4.3 groups and
  assert the row shapes. *Acceptance:* all 10 group rows and their read leaves have named tests;
  the suite records which rows remain semantic; no write leaf is executed. *RFR-41, RFR-42, RFR-43,
  RFR-44, RFR-45, RFR-46, RFR-47, RFR-48, RFR-49, RFR-50, RFR-51.* `tdd-rust-writer`.

---

### RE8 — An operator can change configuration and run destructive commands behind `--yes`

#### RE8.P1 — Generic writes

- **RT80 [PORT]** `set` and `parse_value`. Implement `-t auto/str/int/bool/json` parsing and the
  `setValue` action with `--dry-run`. *Acceptance:* each type parses to the oracle value; `auto`
  matches the oracle's order; a dry-run sends nothing and prints the action (`cli.py:170-188,376-394`).
  *RFR-53.* `tdd-rust-writer`.
- **RT81 [PORT]** `add` and `delete`. Implement `addChild` with `--uid` and `deleteChild` with
  `--dry-run`; `delete` without `--yes` exits 6 and sends nothing. *Acceptance:* the action shape is
  asserted; exit 6 is asserted with zero requests; `--yes` sends exactly one action
  (`cli.py:395-415`). *RFR-53, RFR-39.* `tdd-rust-writer`.
- **RT82 [PORT]** `rpc` and `batch`. Implement arbitrary RPC with `KEY=VAL`/`--json`, the
  `reboot`/`reinitialize` `--yes` gate, and batch execution with per-action results and the
  destructive gate. *Acceptance:* `rpc` without `--yes` exits 6 for the two methods; `batch` reports
  per-action outcomes; `--dry-run` sends nothing (`cli.py:416-462`). *RFR-53, RFR-39, RFR-40.*
  `tdd-rust-writer`.

#### RE8.P2 — Group writes

- **RT83 [PORT]** `host` write leaves. Implement `rename`, `set-type`, `forget` with dry-run and the
  `--yes` gate on `forget`. *Acceptance:* each emits the documented xpath/parameter; `forget` exits 6
  without `--yes`; a dry-run prints the action (`cli.py:630-660`). *RFR-41, RFR-39.*
  `tdd-rust-writer`.
- **RT84 [PORT]** `wifi` write leaves. Implement `set`, `radio-set`, `wps`, `scan` with their flags
  and dry-run. *Acceptance:* each action shape is asserted; a partial `set` sends only supplied
  parameters; `scan` returns the action, not a fabricated result (`cli.py:709-880`). *RFR-42.*
  `tdd-rust-writer`.
- **RT85 [PORT]** `dhcp` and `portfw` write leaves. Implement `reserve`, `unreserve`, `set`, and
  `portfw add/rm/enable/disable`; `unreserve`/`rm` require `--yes`. *Acceptance:* each emits the
  documented action; the destructive pair exits 6 without `--yes`; a non-MAC identifier resolves a
  host (`cli.py:999-1236`). *RFR-43, RFR-44, RFR-39.* `tdd-rust-writer`.
- **RT86 [PORT]** `dmz`, `firewall`, `ddns`, `upnp` and active `diag` writes. Implement `dmz set/off`,
  `firewall level/ping`, `ddns set`, `upnp on/off` and `diag ping/traceroute/nslookup/arping/
  dhcp-servers/speedtest`. *Acceptance:* each action is asserted; an unknown firewall interface exits
  7; every command honours `--dry-run` (`cli.py:1237-1681`). *RFR-45, RFR-46, RFR-47, RFR-48,
  RFR-49.* `tdd-rust-writer`.
- **RT87 [PORT]** `leds on/off`, `system factory-reset` and `system password`. Implement the write
  forms with `--yes` on the destructive ones. *Acceptance:* `leds` sets `LedPowerSaving`; factory
  reset sends `reinitialize`; password sends `changeClearPassword`; each destructive path exits 6
  without `--yes` (`cli.py:1476-1493,1614-1681`). *RFR-59, RFR-50, RFR-39.* `tdd-rust-writer`.
- **RT88 [TEST]** Write-path suite. Assert dry-run shapes, confirmation gates, and zero HTTP requests
  on every `--dry-run`; include a batch with one destructive and one non-destructive action.
  *Acceptance:* every write leaf has a test; a missing `--yes` is exit 6 and zero sends; no test
  executes a live action. *RFR-39, RFR-40, RFR-53, RFR-41, RFR-42, RFR-43, RFR-44, RFR-45, RFR-46,
  RFR-47, RFR-48, RFR-49.* `tdd-rust-writer`.

#### RE8.P3 — System reboot (operator-gated)

- **RT89 [PORT]** `system reboot` command and operator gate. Implement the command with `--dry-run`
  and `--yes`; every automated test uses a mock transport and asserts zero live sends. Reuse RT52's
  pre/post procedure for the operator's live proof. *Acceptance:* `system reboot --dry-run` prints
  the exact action; a mocked `--yes` test asserts one POST; the RT52 script is flagged operator-only
  and refuses an agent context; the live transcript is RT52's operator deliverable, not this task's
  (`cli.py:1619-1625`; ADR-009). *RFR-50, RFR-7.* `tdd-rust-writer`.

---

### RE9 — An operator can inspect and drive a running daemon from the CLI

#### RE9.P1 — Control client and daemon commands

- **RT90 [PORT]** UDS HTTP client and socket discovery. Implement a `reqwest` client over a Unix
  socket, JSON decode, and the socket path from `control.socket_path` in the loaded `config.toml`,
  else the platform default; a missing/refused socket exits 5 with the typed error. *Acceptance:* a real-UDS
  test talks to a fake daemon; the configured path and the default are asserted; no TCP listener exists
  (`DESIGN.md` §11.3). *RFR-70.* `tdd-rust-writer`.
- **RT91 [PORT]** `daemon status`, `daemon config show`, `daemon reload`. Implement the three
  commands and render the daemon's redacted config; surface a rejected reload and print the
  `restart_required` list. *Acceptance:* each command has a UDS test; a rejected reload keeps the CLI
  error envelope and exit code; the config output contains no password (`DESIGN.md` §11.2).
  *RFR-70.* `tdd-rust-writer`.
- **RT92 [PORT]** `daemon check-now` and `daemon stop`. Implement both; a 409 from check-now is
  surfaced with the recorded exit-code decision and is not retried; stop returns 200 and waits for
  the socket to disappear. *Acceptance:* a busy daemon produces 409 and one request; stop produces
  200 and a gone socket; no retry loop (`DESIGN.md` §11.2; §6.5). *RFR-70, RFR-35.*
  `tdd-rust-writer`.
- **RT93 [PORT]** `daemon reboot --yes`. Implement the command with `confirm: true` only after
  `--yes`; every test uses a mock daemon and asserts zero live sends. *Acceptance:* without `--yes`
  the CLI exits 6 and sends nothing; with `--yes` it posts the exact body; the operator-only live
  exercise is documented and never automated (`DESIGN.md` §11.2; ADR-009). *RFR-70, RFR-7.*
  `tdd-rust-writer`.
- **RT94 [TEST]** CLI ↔ daemon integration suite. Run the CLI against a fake daemon over a real UDS
  for all six commands, including the 400/409/502 paths and the missing-socket path. *Acceptance:*
  all six §6.5 rows have in-gate tests; no TCP port is opened; the reboot test is mock-only.
  *RFR-70.* `tdd-rust-writer`.

---

### RE10 — An operator can point the daemon at a modem and get a correct ladder decision

#### RE10.P1 — Config and probes

- **RT95 [PORT]** `config.toml` schema and validation. Define the strict schema (seven sections and
  every key, defaults, ranges); the unknown-section/key rejection and the required-key checks are
  separate validation rules, and all of it validates before any probe. *Acceptance:* each §6.1 row
  has a unit test; a non-positive interval/timeout/threshold fails fast; a port outside 1..=65535
  fails; an empty `modem.host`, `modem.user` or `modem.password` names the key and the
  `config set` fix and exits 8 (`crates/sagemcom-config/src/load.rs`;
  `crates/sagemcom-config/src/validate.rs`). *RFR-66.* `tdd-rust-writer`.
- **RT96 [PORT]** The password field and the `config init` template. Keep `modem.password` in the
  0600 file, wrap it in `SecretString` in the client, and redact it on every read; `sagemcom config
  init` writes the commented template and refuses to overwrite without `--force`. *Acceptance:* an
  empty password exits 8 with `--stdin` in the fix; the secret never appears in `Debug`, a log or
  `GET /v1/config`; `init` writes no secret and is idempotent only with `--force`
  (`crates/sagemcom-config/src/template.rs`; `crates/sagemcom-cli/src/commands/config.rs`).
  *RFR-66.* `tdd-rust-writer`.
- **RT97 [PORT]** Local-link and TCP probes. Implement the `!LOOPBACK && UP && (non-link-local IPv4 or
  IPv6)` predicate with `"auto"` choosing the first matching interface by name, and the
  `TcpStream::connect` probe under `probe_timeout_secs`. *Acceptance:* a table test covers loopback,
  link-local v4/v6, down, and a valid interface; the TCP probe times out without panicking
  (`DESIGN.md` §10.4-§10.5). *RFR-67.* `tdd-rust-writer`.
- **RT98 [PORT]** Site probes. Implement concurrent HTTP GETs with the probe timeout; success is
  status < 400; the step fails only when all sites fail. *Acceptance:* a local test server proves one
  success among failures passes; all-fail fails; a captive-portal 200 passes; the shared probe client
  is used (`DESIGN.md` §10.5). *RFR-67.* `tdd-rust-writer`.

#### RE10.P2 — Ladder decision

- **RT99 [PORT]** Pure ladder decision. Implement `decide` over the link/modem/WAN/site outcomes with
  rules 1–6 (policy rules 7–9 are RE11): link-down skip, modem short-circuit, WAN `Down`/transport
  counts, WAN `Unknown` alone does not, one failure per cycle, success resets. *Acceptance:* each
  §6.2 row has a named unit test; the function is pure and clock-free; the WAN step consumes
  `get_wan_status` (`DESIGN.md` §10.2).
  *RFR-67.* `tdd-rust-writer`.
- **RT100 [TEST]** Config/probe/ladder suite. Add boundary tables for every config field, probe
  fixtures, and the ladder decision matrix; include a Kani harness for `validate`. *Acceptance:* all
  §6.1-§6.2 rows have named tests; the suite runs without a live modem or network; Kani runs in the
  nightly job only (`DESIGN.md` §15.2). *RFR-66, RFR-67.* `tdd-rust-writer`.

---

### RE11 — An operator can run the daemon continuously; it reboots only when policy allows

#### RE11.P1 — Cycle loop and lifecycle

- **RT101 [PORT]** Daemon startup, login and re-login. Parse args, load/validate config, load the
  secret, log in once (auth → exit 3, network → exit 5), and re-login mid-run on an auth/session
  error without counting a failure; three consecutive re-login failures exit 3. *Acceptance:* a mock
  client proves the exit codes and the no-count rule; no password is logged; the in-memory session is
  never the CLI cache (`DESIGN.md` §10.6). *RFR-67.* `tdd-rust-writer`.
- **RT102 [PORT]** Scheduler, coalescing, signals and shutdown. Run a cycle on the interval with the
  tick polled only between cycles (`MissedTickBehavior::Delay`, so a cycle never overlaps and a
  missed tick is coalesced), select on tick/watch/SIGTERM/SIGINT, cancel the in-flight probe,
  `logout` with a 2 s cap, and exit 0 within the 8 s deadline. The socket unlink is RE12's; the
  shared cycle lock arrives with `POST /v1/check`. *Acceptance:* a paused-time functional test proves
  no overlap; shutdown is asserted within the deadline; a second signal still exits cleanly
  (`DESIGN.md` §3.4, §10.7). *RFR-67.* `tdd-rust-writer`.
- **RT103 [PORT]** WAN step integration. Call `get_wan_status` with the API's 15 s timeout from the
  cycle; map `Up`/`Down`/`Unknown`/transport error to the ladder input; an unknown path is
  `Unknown`, not a failure. *Acceptance:* a mock client covers all four outcomes; a transport error
  counts as failure; an unknown path lets the site step run (`DESIGN.md` §10.2; RFR-9). *RFR-9,
  RFR-67.* `tdd-rust-writer`.

#### RE11.P2 — Policy and reboot actuator

- **RT104 [PORT]** Policy decision. Implement the pure `decide(now, state, cfg)` with threshold,
  cooldown freeze and rolling 24 h cap; a manual reboot bypasses threshold/cooldown but is recorded
  and refused at the cap. *Acceptance:* each §6.3 row has a unit test; a reboot is never returned
  while cooling or at the cap; the window is pruned to 24 h (`DESIGN.md` §10.3). *RFR-68.*
  `tdd-rust-writer`.
- **RT105 [PORT]** Reboot actuator. Wire the policy decision to the API's `reboot` through the
  client, with a mock in every test; reset the counter and enter cooldown on success; a failure is
  logged and does not retry the reboot. *Acceptance:* the mock records exactly one call at the
  threshold; a link-down cycle makes zero calls; a cooldown cycle makes zero calls; the test never
  opens a live connection (`DESIGN.md` §10.2-§10.3, §15.4). *RFR-68, RFR-7.* `tdd-rust-writer`.
- **RT106 [TEST]** Daemon cycle functional suite. Run the loop with paused time and a mock
  modem/probe set: no reboot on link down, exactly one at N failures, no second in cooldown, no 13th
  in 24 h, no overlap, clean shutdown. *Acceptance:* each scenario has a named test; reboot calls are
  counted, never executed; the suite is in the gate. *RFR-68.* `tdd-rust-writer`.
- **RT107 [DOC]** Operator daemon acceptance procedure. Write the operator checklist for running the
  daemon against the live modem: start, observe one cycle in `/v1/status`, exercise `POST /v1/reboot`
  once (operator-only), verify recovery, stop and uninstall. *Acceptance:* the procedure is
  operator-only and refuses an agent context; it records pre/post WAN state and the reboot count; the
  transcript is committed redacted (`PARITY.md` §5.4–§5.7, §6.7). *RFR-68.*
  `shell-code-writer`.

---

### RE12 — An operator can query and reconfigure a running daemon over the local socket

#### RE12.P1 — Socket server

- **RT108 [PORT]** UDS lifecycle. Create the parent 0700, unlink a stale socket, bind, chmod 0600,
  serve, and unlink on clean shutdown; never unlink a live socket; an optional peer-uid check returns
  403 on mismatch; no TCP listener. *Acceptance:* an integration test asserts mode 0600, the
  stale/live distinction and the unlink-on-shutdown; a second bind fails with a clear error
  (`DESIGN.md` §11.1). *RFR-69.* `tdd-rust-writer`.

#### RE12.P2 — Endpoints

- **RT109 [PORT]** `GET /v1/status`. Return the documented snapshot (uptime, last check with steps,
  consecutive failures, last reboot, reboots/24 h, cooldown remaining, WAN state, version) with UTC
  RFC 3339 timestamps without `chrono`. *Acceptance:* a real-UDS test asserts every field and the
  timestamp format; a clock-free formatter is unit-tested; no secret appears (`DESIGN.md` §11.2).
  *RFR-69.* `tdd-rust-writer`.
- **RT110 [PORT]** `GET /v1/config` and `POST /v1/reload`. Return the effective config redacted;
  re-read and validate the file, swap it in memory, and return `restart_required` for the fields
  built at startup; the daemon never writes the file. *Acceptance:* a reload of one field applies
  live; an invalid file returns an error and leaves the running config untouched; the response names
  the restart-required fields; the view contains no password (`DESIGN.md` §11.2).
  *RFR-69.* `tdd-rust-writer`.
- **RT111 [PORT]** `POST /v1/check`. Run one cycle synchronously; 200 with the result, 409 when a
  cycle is running, 502 on modem failure; use `try_lock`, never a queue. *Acceptance:* a busy daemon
  returns 409; a modem failure returns 502; a successful check writes the status snapshot
  (`DESIGN.md` §11.2, §3.4). *RFR-69.* `tdd-rust-writer`.
- **RT112 [PORT]** `POST /v1/reboot`. Require `{"confirm": true}`, return 202, 400 without confirm,
  409 at the cap, 502 on modem failure; use a mock client in every test and record the reboot in the
  window. *Acceptance:* the four status codes are asserted; the mock records one call on 202 and none
  on 400/409; the live path is operator-only (`DESIGN.md` §11.2; ADR-009). *RFR-69, RFR-7, RFR-68.*
  `tdd-rust-writer`.
- **RT113 [PORT]** `POST /v1/stop` and the error body. Return 200, unlink the socket and exit 0; all
  errors use `{"error":{"type","message","field"?}}` with the stderr ASCII rule. *Acceptance:* stop
  returns before exit and the socket disappears; a validation error body is byte-asserted; a
  non-ASCII message is ASCII-escaped (`DESIGN.md` §11.2, §12.3). *RFR-69, RFR-32.*
  `tdd-rust-writer`.
- **RT114 [TEST]** Real-UDS control-plane suite. Exercise every endpoint, the permission mode, the
  stale-socket lifecycle, the 409/502 paths, and the stop/unlink path. *Acceptance:* every §6.4 row
  has an in-gate integration test; the reboot endpoint is mock-only; no TCP port is opened.
  *RFR-69.* `tdd-rust-writer`.

---

### RE13 — An operator can install and remove the daemon as a user service

#### RE13.P1 — Install artifacts

- **RT115 [PORT]** `init`, `install`, `uninstall`. Implement the three subcommands; `install` renders
  a static LaunchAgent plist (macOS ARM) or a `systemd --user` unit (Linux), writes it, prints the
  enable command, and never starts the service; `uninstall` stops and removes the unit/plist, leaving
  config and logs. *Acceptance:* each subcommand has a functional test with a temp home; `init`
  refuses to overwrite without `--force`; no `plist` crate and no `sd-notify` are used
  (`DESIGN.md` §10.8, §8). *RFR-71.* `tdd-rust-writer`.
- **RT116 [TEST]** Template-rendering suite. Golden-test both rendered templates with substituted
  paths and assert the keys (`RunAtLoad`, `KeepAlive`, `Umask`, `ProgramArguments`;
  `Restart=on-failure`, `TimeoutStopSec=10`, `Type=simple`). *Acceptance:* mac and Linux goldens are
  in the gate; a changed path fails the golden; the unit passes `systemd-analyze verify` where
  available (`ARCHITECTURE.md` §8). *RFR-71.* `tdd-rust-writer`.

#### RE13.P2 — Operator install acceptance

- **RT117 [DOC]** Operator install runbook and record. Write `docs/runbooks/daemon-install.md` with
  the exact commands for macOS ARM and Linux ARM/x86, the log/socket paths, the enable command, and
  the uninstall/rollback path; record the operator's execution. *Acceptance:* the operator installs,
  inspects with `sagemcom daemon status`, stops and uninstalls on both platforms; the record names the
  date and the observed status; nothing is left running (`PARITY.md` §6.7). *RFR-71, RFR-74.*
  `senior-software-developer`.

---

### RE14 — A reviewer can prove every parity row is `match`, `fixed`, or a named exclusion

#### RE14.P1 — Fixture manifest and capture

- **RT118 [INFRA]** Fixture manifest and offline verifier. Finalize `fixtures/python-sagemcom-api/
  manifest.json` (SHA-256, capture command, pin, kind per fixture) and `scripts/fixtures-verify.sh`;
  include the synthesized fixtures with `oracle: false`. *Acceptance:* the verifier re-computes every
  hash offline and exits 0; a single-byte change fails it; `PARITY.md` §8 item 2 is satisfied.
  *RFR-72.* `shell-code-writer`.
- **RT119 [TEST]** Capture harness. Finalize the agent-safe capture script (login, getValue, WAN,
  dry-run reboot) with redaction and the secret-hygiene checklist; the operator-only live reboot is a
  separate script (RT52). *Acceptance:* a dry-run of the harness exits 0 and sends nothing; it refuses
  to write a value matching the secret regex; every captured file is listed in the manifest
  (`PARITY.md` §5.4–§5.7). *RFR-72.* `shell-code-writer`.
- **RT120 [TEST]** Synthesized fixtures for the three unsupported models. Add PortMapping,
  SpeedTestResult and WanStatus fixtures derived from the oracle shapes, labelled `oracle: false`,
  with a manifest row and a test that parses them. *Acceptance:* each fixture parses into its model;
  the manifest marks it non-oracle; no row is promoted to `match` on a synthesized fixture alone
  (`PARITY.md` §5.6, §7.3). *RFR-72, RFR-29, RFR-30.* `tdd-rust-writer`.

#### RE14.P2 — Parity promotion and cutover audit

- **RT121 [DOC]** Parity promotion ledger. Maintain a ledger mapping each parity row to its gate test
  and the PR that flipped it; a row flips only in the same PR as its test. *Acceptance:* every
  `match` row has a ledger line and a named test; no row flips in a different PR; the ledger is
  re-derived from `PARITY.md`, not copied (`PARITY.md` §2.3, §8 item 9). *RFR-72.*
  `senior-software-developer`.
- **RT122 [DOC]** Cutover audit. Re-count 156 oracle rows and 40 daemon rows, list every
  `unverified`/`mismatch` row and every carried `BLOCKING` item with its status (including RE13.P2
  and the Kani row), run the "no agent reboot" sweep, and record the result in
  `docs/REVIEW-FINDINGS.md`. *Acceptance:* the gate totals table is re-derived; every exclusion is in
  §7.2; the sweep over `crates/`, `scripts/` and `.github/` finds only mocks, dry-runs, field names,
  the production actuator and the operator script; the audit is green or lists the named blockers.
  *RFR-72.* `senior-software-developer`.

---

### RE15 — A maintainer can ship a green-gated release with complete docs

#### RE15.P1 — CI gate

- **RT123 [INFRA]** Full CI gate. Add the remaining jobs (`gitleaks`, `cargo deny`, `cargo audit`,
  `cargo machete`, MSRV, `drift` wiring `scripts/fixtures-verify.sh` and
  `scripts/parity-tests-verify.sh --check`, the no-skip check and the live-reboot grep) and an
  `if: always()` aggregator that fails when a heavy job was skipped; ban trigger-level `paths:`.
  Create `scripts/validate-rust.sh` from the same job list. *Acceptance:* a failing test fails the
  gate; a skipped heavy job fails the aggregator; the parity-test verifier fails when a
  `match`/`fixed` row names a test that `cargo nextest list -P <profile>` does not contain; the
  required contexts match `CI-AND-RELEASE.md`; coverage below 90/90 or a zero branch count fails
  (`CI-AND-RELEASE.md` §3–§5). *RFR-73.* `config-writer`.

#### RE15.P2 — Release and docs

- **RT124 [INFRA]** Signed release pipeline. Add the tag-driven workflow with tag == workspace
  version, tag ancestor of `main`, a pinned glibc build with a `GLIBC <=` assert, a Developer
  ID-signed and notarized macOS `.pkg` (both binaries, service templates, `LICENSE`, `README.txt`,
  `config.toml.example`) inside a signed and notarized `.dmg`, arm64/amd64 Ubuntu `.deb`,
  `SHA256SUMS` + minisign, and a round-trip re-download/verify job. Apple identifiers come from
  `vars.*`; certificates, the App Store Connect key and the minisign secret from `secrets.*`. No
  `.tar.gz`, no installer bootstrap. *Acceptance:* the tag/version/ancestry guard selftest passes; a
  tag that is not an ancestor of `main` and a tag that does not equal the workspace version both
  fail; the payload list is staged in full; the round-trip jobs verify the published
  `.dmg`/`.pkg`/`.deb` (`CI-AND-RELEASE.md` §6–§7). The tag-driven dry run needs the operator's
  signing material and a tag, so it is a named `BLOCKING:` and its Exit is not claimed. *RFR-73.*
  `config-writer`.
- **RT125 [DOC]** `CI-AND-RELEASE.md` and runbooks. Write the gate and release doc from the workflows,
  the porting/daemon runbooks, and the operator reboot/install procedures index. *Acceptance:* every
  workflow job is described; a not-yet-built guard is marked planned, never stated as present; the
  failure table and release checklist are complete (`CI-AND-RELEASE.md` §3–§11). *RFR-74.*
  `senior-software-developer`.
- **RT126 [DOC]** README, epic sheets and execution prompts. Update the README (install, usage,
  platform support, daemon caveat), produce one 12-section sheet and one execution prompt per epic
  using the frozen IDs, record the ID-integrity check in `REVIEW-FINDINGS.md`, and correct the cutover
  blocker inventory: a named `BLOCKING:` or exclusion for `get_logs`, `run_speed_test`,
  `get_wan_status`/`WanStatus` and the legacy `login`/`logout` halves, the `logout` profile citation,
  and `PARITY.md` §8.1's "all 12 API rows" sentence. *Acceptance:* every epic has a sheet and a prompt
  that cite this plan's IDs without renumbering; the README commands run; the ID-integrity row is
  green (`docs/00-README.md` §ID namespace; `PROJECTPLAN.md` §5.8); every `unverified` row maps to a
  named open blocker or exclusion. *RFR-74.* `senior-software-developer`.

---

### 4.1 WBS-100 check (authored by construction, re-run in RT122)

The unit of the WBS is the task. Each epic's phases partition its tasks exactly once; no task appears
in two phases and no task is unparented. The fractions below are exact, not rounded.

| Epic | Phase → task count | Total | Fraction check |
|---|---|---|---|
| `RE0` | P0=7, P1=11, P2=2 | 20 | 7/20 + 11/20 + 2/20 = 20/20 = 100% |
| `RE1` | P1=5, P2=3 | 8 | 5/8 + 3/8 = 8/8 = 100% |
| `RE2` | P1=4, P2=3 | 7 | 4/7 + 3/7 = 7/7 = 100% |
| `RE3` | P1=4, P2=7 | 11 | 4/11 + 7/11 = 11/11 = 100% |
| `RE4` | P1=3, P2=4 | 7 | 3/7 + 4/7 = 7/7 = 100% |
| `RE5` | P1=5, P2=2 | 7 | 5/7 + 2/7 = 7/7 = 100% |
| `RE6` | P1=2, P2=5 | 7 | 2/7 + 5/7 = 7/7 = 100% |
| `RE7` | P1=4, P2=5, P3=4 | 13 | 4/13 + 5/13 + 4/13 = 13/13 = 100% |
| `RE8` | P1=3, P2=6, P3=1 | 10 | 3/10 + 6/10 + 1/10 = 10/10 = 100% |
| `RE9` | P1=5 | 5 | 5/5 = 100% |
| `RE10` | P1=4, P2=2 | 6 | 4/6 + 2/6 = 6/6 = 100% |
| `RE11` | P1=3, P2=4 | 7 | 3/7 + 4/7 = 7/7 = 100% |
| `RE12` | P1=1, P2=6 | 7 | 1/7 + 6/7 = 7/7 = 100% |
| `RE13` | P1=2, P2=1 | 3 | 2/3 + 1/3 = 3/3 = 100% |
| `RE14` | P1=3, P2=2 | 5 | 3/5 + 2/5 = 5/5 = 100% |
| `RE15` | P1=1, P2=3 | 4 | 1/4 + 3/4 = 4/4 = 100% |
| **Total** | **34 phases** | **127** | **127/127 = 100%** |

**Three invariants checked:**

1. **Children sum to the parent.** Every epic row above sums to exactly its task count; the total is
   127. No phase is empty and no task sits outside a phase.
2. **Every source requirement maps to at least one task.** `PARITY.md` §3–§4 has 156 rows and §6 has
   40; the §4.0 arithmetic maps them into `RFR-1`–`RFR-71` and each RFR row names at least one task.
   The four non-oracle RFRs (`RFR-0`, `RFR-72`–`RFR-74`) cover enablement, fixtures, CI and docs.
3. **Every task rolls up to exactly one parent.** Each `RTnn` appears under one `#### REn.Pm` heading
   and in one epic; the §3 phase gates list the tasks they gate. RT122 re-runs the check on the
   delivered tree.

---

## 5. CROSS-CUTTING

### 5.1 Testing and TDD

- **The closed allowlist** (`rules/coding-guidelines.md`): **unit** and **functional** are always
  required; **integration** is required where a real boundary exists (HTTP transport, UDS control
  plane, fake modem); **smoke** is optional and covers the two binaries booting. No other category
  exists; a technique (golden, table-driven, state-transition, property) lives inside a category.
- **Unit tests** mock every I/O boundary with `mockall`/`wiremock`; no hand-rolled fake transport.
  **Functional tests** drive a command end-to-end against the loopback fake modem. **Integration
  tests** bind `127.0.0.1:0` or a temp-dir UDS. **Smoke tests** run `sagemcom --help` and
  `sagemcom-daemon --help`.
- **TDD cycle:** Red → Green → Refactor → validate. The code-complete milestone is all production
  code compiling and lint-clean; the test-complete milestone is the full suite written and passing
  at coverage. Fast targeted unit tests run during the cycle; the full suite runs at test complete.
- **Coverage:** one 90% target over Rust line **and** branch, measured over the merged `unit` +
  `functional` profiles (two `llvm-cov nextest --no-report --branch` runs, then the JSON report
  assert) because the CLI handlers are proven by `kind(test)` tests; non-zero line and branch
  counts, no exclusion, no `#[ignore]`, no feature-gated-off test. A row with a skipped test is
  `unverified` and blocks cutover.
- **Merge gate vs release gate:** the CI merge gate runs `-P unit` only (plus fmt, clippy, rustdoc,
  coverage, deny, machete, hack); `-P functional` and `-P integration` are **local release gates**
  run before a tag, never CI jobs (`CI-AND-RELEASE.md` §4.9). A `match` row may name a unit test or
  a local-release-gate test (`PARITY.md` §2.3).
- **Kani** proves the pure leaves (`auth` hex shape, `decamelize`, `quote`, `policy::decide`,
  `policy::window`, `config::validate`) in the nightly job; it is not a category and not the normal
  gate. Mutation testing is not used.
- **Byte vs semantic:** every test that claims byte equality proves the three conditions in
  `PARITY.md` §2.2 on its fixture (float spelling, key order, per-stream escaping); a failing
  condition downgrades the row to `semantic` with a recorded reason, never silently.
- **The reboot rule in tests:** every `reboot` occurrence in a test is a mock, a `--dry-run`, or the
  operator script. RT122's grep enforces it.

### 5.2 CI gates

- **Main is PR-only.** One PR per epic on `topic/<epic>-<name>`, squash-merge, delete the branch;
  Conventional Commits with the crate as scope; no AI attribution.
- **The gate:** `fmt --check` → `gitleaks` → `clippy -D warnings` → `rustdoc -D warnings` →
  `cargo test --doc` → `nextest -P unit` → coverage 90/90 line+branch → `cargo deny` → `cargo machete`
  → MSRV (`cargo hack --rust-version`) → fixture verification (`scripts/fixtures-verify.sh`) →
  parity-test verification (`scripts/parity-tests-verify.sh`). `-P functional` and `-P integration`
  are local release gates, not merge-gate jobs.
- **Aggregator:** every gate workflow ends in an `if: always()` job whose name is the required
  context's second half and which **fails when the path filter fired and the heavy job was skipped**.
  Trigger-level `paths:`/`paths-ignore:` are banned. A green check with nothing run is a failure.
- **No false green:** a parity row flips only in the PR that adds its green test in the unit gate or
  a local release gate. A skipped or ignored test cannot prove a row.
- **Kani and the operator scripts** are separate jobs/activities, never required contexts for the
  normal PR gate.

### 5.3 Security

- **Secrets:** password from `modem.password` in the 0600 `config.toml`, never argv-required, never
  logged. The daemon wraps it in `SecretString` and exposes it only at the login call site; the CLI
  and daemon redact it in `config get`/`config list` and `GET /v1/config`. `Debug` redacts
  `ClientConfig`, `Session` and auth material. No environment variable sets a setting.
- **Cache:** `0600`, keyed-HMAC file name (RD-2), 32-byte key at `0600`, atomic write. The cache
  contains a session id and nonce, never a password.
- **Control plane:** UDS only, parent `0700`, socket `0600`, optional peer-uid 403; no TCP, no token,
  no TLS. A stray `curl` cannot reboot: `POST /v1/reboot` requires `confirm: true`.
- **Redaction:** oracle-exact key-suffix rule and exempt sentinels on user-visible output;
  `--show-secrets` is the only bypass; XPath-aware hardening applies only to debug output and must
  not change rendered bytes.
- **Supply chain:** exact pins in the workspace, `cargo deny` + `gitleaks` in the gate, no banned
  crates (`async-trait`, `chrono`, `ureq` in the async app), no OpenSSL/system TLS.
- **The reboot boundary:** no agent, subagent, CI job or test may issue a live reboot. The only live
  paths are the operator scripts (RT52, RT89, RT107) and the operator-run daemon. ADR-009 and the
  README state this.

### 5.4 Migration and coexistence

- The Rust CLI installs as `sagemcom`; the Python tool remains `saltrouter` until cutover. They do
  not share a config file or session cache; the Rust cache is under `~/.cache/sagemcom`, the Python
  one under `~/.cache/saltrouter`.
- `SALTROUTER_*` environment names are read as a fallback during migration (RT61) and are deprecated
  after cutover; the plan records the deprecation, not a silent removal.
- The cutover gate is `PARITY.md` §8: Python is removed only when every in-scope row is `match` or a
  named `fixed`/exclusion and the operator has recorded the live reboot/daemon evidence. A row left
  `unverified` is a blocker, not a "later".

### 5.5 Rollout and rollback

- **Rollout:** merge to `main` behind the gate; install with the operator runbook; the daemon is
  started explicitly (`install` never starts it silently); observe one `/v1/status` cycle before
  leaving it running.
- **Rollback:** stop and uninstall the service, remove the binaries, delete the Rust cache/config if
  desired. There is no data migration and no destructive change to the modem. The Python tools remain
  usable throughout the coexistence window.
- **Rehearsal:** the release round-trip job (RT124) re-downloads and verifies the artifact; the
  operator install/uninstall record (RT117) is the packaging rehearsal.

### 5.6 Engineering standards

- Rust edition 2024, `resolver = "3"`, virtual-root workspace, `crates/*`; `#![forbid(unsafe_code)]`
  at every crate root; no `unwrap`/`expect`/panic in production; typed `thiserror` errors in the
  library, `anyhow` only in binaries.
- Library-first dependencies with exact pins; `[workspace.dependencies]` with
  `default-features = false`; promote a dependency on first use; no speculative crate.
- One-way dependency rule: `sagemcom-api` ← `sagemcom-cli` and `sagemcom-api` ← `sagemcom-daemon`;
  the binaries never depend on each other. `CODE_STRUCTURE.md` is the boundary.
- Standards files: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
  `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-SHELL.md` for scripts, `CODINGSTANDARDS-COPYRIGHT.md`;
  the porting runbook for Python→Rust idioms.

### 5.7 Operations and SLOs

- **Daemon defaults:** interval 60 s, probe timeout 5 s, threshold 5 failures, cooldown 1800 s,
  cap 12 reboots per rolling 24 h **per daemon lifetime** (the window is in-memory). A cycle can take
  up to 25 s; below 30 s interval logs a warning; cycles never overlap.
- **Observability:** `/v1/status` is the one-command answer; `tracing` logs the cycle outcome, step,
  failure count, cooldown and reboot reason, never secrets. macOS logs to 0600 files; Linux to
  journald.
- **SLO:** a local link fault causes **zero** reboots; a sustained ISP fault causes at most one
  reboot per cooldown and at most 12 per daemon lifetime. The rolling 24 h window is in-memory, so a
  daemon restart clears it; the cap bounds reboots **per daemon lifetime**, not across restarts
  (`DESIGN.md` §10.3).
- **No cloud access:** everything runs on the operator's host and LAN; the plan has no cloud
  dependency.

### 5.8 Documentation and traceability maintenance

- `PROJECTPLAN.md` is the plan of record; `PARITY.md` is the cutover gate; `ARCHITECTURE.md` and
  `DESIGN.md` are the design. A scope or design change updates all affected docs in the same PR.
- IDs are frozen. New work appends a task (`RTnn` with the next free number) and the next free
  trace number; no renumbering, no aliasing of a source id.
- Every phase Exit is restated in its epic sheet; the execution prompt cites the same IDs. RT126
  produces those artifacts and RT122 checks the ID graph before cutover.

---

## 6. Risk register

Likelihood/impact are qualitative; the trigger is the observable that moves the risk from "watch" to
"act".

| ID | Risk | Mitigation | Trigger |
|---|---|---|---|
| `R-1` | An agent or test issues a live modem reboot | Every reboot task is mock-only; operator scripts refuse an agent context; RT122 greps tests/CI; ADR-009 and AGENTS.md state the rule | Any `reboot` in a test without a mock/dry-run; any live host in CI |
| `R-2` | REST `/api/v1` has no hardware evidence and the cookie name is firmware-defined | RT32/RT34 fake-modem tests; the REST `BLOCKING` stays open until an operator capture; scope amendment is the fallback | RE2.P2 exit; any REST row claimed `match` without evidence |
| `R-3` | `gui_xpaths.json` provenance blocks bundling | RT05 assessment; named exclusion with a typed error is acceptable and recorded in `PARITY.md` §7.2 | RT05 returns unresolved; `paths` would need the asset |
| `R-4` | pyhumps acronyms (`SNMP`, `CLID`, `gui_firmware_version`) map unexpectedly | RT03 pins the literal output before serde names are fixed; unknown fields stay ignored | A model fixture key differs from the pinned mapping |
| `R-5` | Float formatting breaks a `byte` claim | RT04 corpus; every byte row carries the three-condition proof; downgrade to semantic with a reason | A float fixture differs between `json.dumps` and serde |
| `R-6` | `WanStatus` xpath set is incomplete | RT50 keeps leaves optional; the ladder treats `Unknown` as a skip; operator capture validates | A live `IP_DATA` reply has leaves the model drops |
| `R-7` | A reboot is sent twice after a dropped connection | `ConnectorOnly` retries only connector errors; RT47 asserts no retry after send | A retry test after `ServerDisconnected` passes unexpectedly |
| `R-8` | False green parity rows | A row flips only in the PR with its gate test; RT121 ledger; RT122 audit; no `#[ignore]` | A `match` row's test is skipped, filtered or absent |
| `R-9` | `axum` 0.8 does not serve `UnixListener` directly | RT02 proves the shape before RE12; the hyper `http1` loop is the fallback | RT02 or RT108 fails to compile/serve |
| `R-10` | The 61 untested CLI leaves drift from the oracle | Synthesized cases per leaf (RT78/RT79/RT88); `--dry-run` for writes; read-only captures for reads | A synthesized row has no source citation or no test |
| `R-11` | Secrets leak through cache, argv, logs or fixtures | Keyed-HMAC cache, `SecretString`, redaction, gitleaks, capture checklist | A fixture/transcript contains a credential or auth key |
| `R-12` | The daemon reboots on a local link flap | Link gate skips the cycle with the counter unchanged; RT106 asserts zero reboots on link down | A link-down test records a failure or a reboot |
| `R-13` | The user-level service stops at logout | Documented; `loginctl enable-linger` on Linux; root service is the documented opt-in | Operator reports a gap after logout |
| `R-14` | Fixture drift after a pin change | Manifest SHA-256 + offline verifier; a changed pin is a re-baseline, never a silent bump | `fixtures-verify` fails or a pin moves |
| `R-15` | macOS ARM and Linux ARM/x86 diverge | CI runs the Linux gate; operator install smoke covers macOS ARM and Linux; templates are golden-tested | A platform-specific test fails or an install record is missing |
| `R-16` | Kani/nightly toolchain churn blocks the proof job | Kani is nightly-only, separate from the PR gate; pure functions are also unit-tested | Nightly Kani job red while the PR gate is green |
| `R-17` | Operator availability blocks the live evidence | The mocked skeleton proceeds without hardware; RT18/RT52/RT107 are operator-gated tasks with recorded `BLOCKING` | RE0.P2, M5 or M9 gate cannot be met |
| `R-18` | Scope creep into excluded surfaces (ICMP, gRPC, Windows, crates.io) | Exclusions are named in §1.4 and `PARITY.md` §7.2; a change requires a plan + ADR update | A task references an excluded surface |

---

## 7. Milestones and sizing

| Milestone | Content | T-shirt | Critical path |
|---|---|---|---|
| `M0` | Phase 0 spikes pass (or their `BLOCKING` recorded); no port code starts | S | yes |
| `M1` | Walking skeleton + operator live read baseline (RE0) | M | yes |
| `M2` | API request pipeline + four auth methods + REST/AUTO (RE1–RE2) | L | yes |
| `M3` | API values, models, logs/WAN, raw actions, public surface (RE3–RE5) | L | yes (RE3–RE4) |
| `M4` | CLI framework + read parity (RE6–RE7); the operator can read the modem with Rust | L | yes |
| `M5` | CLI write/destructive parity (RE8); live reboot transcript recorded by the operator | M | feeder |
| `M6` | Daemon config/probes/ladder/lifecycle/policy (RE10–RE11) | L | yes |
| `M7` | Control plane + CLI daemon group (RE12, RE9) | M | yes |
| `M8` | Service packaging + operator install on macOS ARM and Linux (RE13) | S | yes |
| `M9` | Fixtures, parity promotion, cutover audit (RE14) | M | yes |
| `M10` | Full CI gate, release pipeline, docs, sheets/prompts (RE15) | M | yes |

**Critical path.** `RE0 → RE1 → RE2 → RE3 → RE4 → RE11 → RE12 → RE9 → RE13 → RE14 → RE15`, with
`RE10` feeding RE11 in parallel and `RE5`, `RE6 → RE7 → RE8` running as feeder branches whose output
RE14 needs before M9. The path is gated at five points that cannot be compressed by more writers:
Phase 0 evidence (M0), the walking skeleton (M1), the REST hardware decision (RE2.P2), the live
reboot transcript (M5/M9), and the parity audit (M9).

**Sizing summary.** 16 epics, 34 phases, 127 tasks; 84 tasks are `PORT`, 28 are `TEST`, 6 are
`INFRA`, and 9 are `DOC` (the per-task tags in §4 are authoritative). The API oracle is 1,315 LOC
(924 code, 7 files); the CLI oracle is 2,281 LOC plus the 368 KB catalog; the daemon is new code with
a 42-row self-spec. No task lists more than one module boundary, and no phase is horizontal.

**Definition of plan-done.** M10 is reached only when: the gate is green on `main`; every oracle row
is `match`/`fixed`/named exclusion; every daemon self-spec row is `match`; the operator has recorded
the live read, live reboot (or its cutover blocker) and both installs; the signed release dry run has
run green on a pre-release tag; `REVIEW-FINDINGS.md` shows a clean ID-integrity row; and no
`BLOCKING`/`todo!()` remains in the delivered tree.
