# Epic index — sagemcom-cli-rs

The execution artifacts for `PROJECTPLAN.md`. One 12-section task sheet and one paste-and-run
execution prompt per epic, `RE0`–`RE15`. The plan decides *what* is built; these files make each
epic runnable by an agent that has never seen the planning session.

**Read order for an executing agent:** this index → the epic's prompt → the epic's sheet → the
files the prompt names. Neither artifact adds, drops, merges, splits, or re-scopes a plan task.

**Global hard rule (applies to every epic):** no agent reboots the modem. Every reboot-related task
is mock-only, `--dry-run`, or operator-gated; the live reboot acceptance test is operator-only and
specified in [`runbooks/live-acceptance.md`](runbooks/live-acceptance.md). An agent may read that
runbook and prepare commands; it may not execute a reboot.

**Citation note.** Capture and transcript sections live in `PARITY.md` §5.4–§5.7 (agent-safe
captures, operator-only live acceptance, synthesized fixtures, secret hygiene); the plan and the
sheets cite those sections directly. `PINS.md` is a short, unnumbered pins file and is cited only for
the oracle pins themselves.

---

## Sheet and prompt index

| # | Sheet | Prompt | Epic | Phase(s) | Milestone | Status | Topic branch |
|---:|---|---|---|---|---|---|---|
| 00 | [`epic-task-sheets/00-RE0-walking-skeleton.md`](epic-task-sheets/00-RE0-walking-skeleton.md) | [`execution-prompts/00-RE0-walking-skeleton.md`](execution-prompts/00-RE0-walking-skeleton.md) | `RE0` | P0, P1, P2 | M0, M1 | `merged` | `topic/re0-walking-skeleton` (deleted) |
| 01 | [`epic-task-sheets/01-RE1-request-pipeline.md`](epic-task-sheets/01-RE1-request-pipeline.md) | [`execution-prompts/01-RE1-request-pipeline.md`](execution-prompts/01-RE1-request-pipeline.md) | `RE1` | P1, P2 | M2 | `merged` | `topic/re1-request-pipeline` (deleted) |
| 02 | [`epic-task-sheets/02-RE2-auth-and-rest.md`](epic-task-sheets/02-RE2-auth-and-rest.md) | [`execution-prompts/02-RE2-auth-and-rest.md`](execution-prompts/02-RE2-auth-and-rest.md) | `RE2` | P1, P2 | M2 | `merged` | `topic/re2-auth-and-rest` (deleted) |
| 03 | [`epic-task-sheets/03-RE3-values-and-models.md`](epic-task-sheets/03-RE3-values-and-models.md) | [`execution-prompts/03-RE3-values-and-models.md`](execution-prompts/03-RE3-values-and-models.md) | `RE3` | P1, P2 | M3 | `merged` | `topic/re3-values-and-models` (deleted) |
| 04 | [`epic-task-sheets/04-RE4-actions-logs-wan.md`](epic-task-sheets/04-RE4-actions-logs-wan.md) | [`execution-prompts/04-RE4-actions-logs-wan.md`](execution-prompts/04-RE4-actions-logs-wan.md) | `RE4` | P1, P2 | M3 | `merged` | `topic/re4-actions-logs-wan` (deleted) |
| 05 | [`epic-task-sheets/05-RE5-action-primitive-public-api.md`](epic-task-sheets/05-RE5-action-primitive-public-api.md) | [`execution-prompts/05-RE5-action-primitive-public-api.md`](execution-prompts/05-RE5-action-primitive-public-api.md) | `RE5` | P1, P2 | M3 | `merged` | `topic/re5-action-primitive-public-api` (deleted) |
| 06 | [`epic-task-sheets/06-RE6-cli-framework.md`](epic-task-sheets/06-RE6-cli-framework.md) | [`execution-prompts/06-RE6-cli-framework.md`](execution-prompts/06-RE6-cli-framework.md) | `RE6` | P1, P2 | M4 | `merged` | `topic/re6-cli-framework` (deleted) |
| 07 | [`epic-task-sheets/07-RE7-cli-read-surface.md`](epic-task-sheets/07-RE7-cli-read-surface.md) | [`execution-prompts/07-RE7-cli-read-surface.md`](execution-prompts/07-RE7-cli-read-surface.md) | `RE7` | P1, P2, P3 | M4 | `merged` | `topic/re7-cli-read-surface` (deleted) |
| 08 | [`epic-task-sheets/08-RE8-cli-writes.md`](epic-task-sheets/08-RE8-cli-writes.md) | [`execution-prompts/08-RE8-cli-writes.md`](execution-prompts/08-RE8-cli-writes.md) | `RE8` | P1, P2, P3 | M5 | `merged` | `topic/re8-cli-writes` (deleted) |
| 09 | [`epic-task-sheets/09-RE9-daemon-cli.md`](epic-task-sheets/09-RE9-daemon-cli.md) | [`execution-prompts/09-RE9-daemon-cli.md`](execution-prompts/09-RE9-daemon-cli.md) | `RE9` | P1 | M7 | `merged` | `topic/re9-daemon-cli` (deleted) |
| 10 | [`epic-task-sheets/10-RE10-daemon-ladder-inputs.md`](epic-task-sheets/10-RE10-daemon-ladder-inputs.md) | [`execution-prompts/10-RE10-daemon-ladder-inputs.md`](execution-prompts/10-RE10-daemon-ladder-inputs.md) | `RE10` | P1, P2 | M6 | `merged` | `topic/re10-daemon-ladder-inputs` (deleted) |
| 11 | [`epic-task-sheets/11-RE11-daemon-runtime-policy.md`](epic-task-sheets/11-RE11-daemon-runtime-policy.md) | [`execution-prompts/11-RE11-daemon-runtime-policy.md`](execution-prompts/11-RE11-daemon-runtime-policy.md) | `RE11` | P1, P2 | M6 | `merged` | `topic/re11-daemon-runtime-policy` (deleted) |
| 12 | [`epic-task-sheets/12-RE12-control-plane.md`](epic-task-sheets/12-RE12-control-plane.md) | [`execution-prompts/12-RE12-control-plane.md`](execution-prompts/12-RE12-control-plane.md) | `RE12` | P1, P2 | M7 | `merged` | `topic/re12-control-plane` (deleted) |
| 13 | [`epic-task-sheets/13-RE13-service-packaging.md`](epic-task-sheets/13-RE13-service-packaging.md) | [`execution-prompts/13-RE13-service-packaging.md`](execution-prompts/13-RE13-service-packaging.md) | `RE13` | P1, P2 | M8 | `blocked (P1 merged)` | `topic/re13-service-packaging` (deleted) |
| 14 | [`epic-task-sheets/14-RE14-parity-cutover.md`](epic-task-sheets/14-RE14-parity-cutover.md) | [`execution-prompts/14-RE14-parity-cutover.md`](execution-prompts/14-RE14-parity-cutover.md) | `RE14` | P1, P2 | M9 | `merged (audit NOT GREEN)` | `topic/re14-parity-cutover` (deleted) |
| 15 | [`epic-task-sheets/15-RE15-release-and-docs.md`](epic-task-sheets/15-RE15-release-and-docs.md) | [`execution-prompts/15-RE15-release-and-docs.md`](execution-prompts/15-RE15-release-and-docs.md) | `RE15` | P1, P2 | M10 | `blocked (P2 dry run unexecuted)` | `topic/re15-release-and-docs` (deleted) |

Every pair is 1:1: the same epic, the same `RTnn` list, the same `RFR-n` traces, the same gate.
A prompt whose tasks differ from its sheet is a defect to fix in the same PR.

---

## Status board

| Epic | Status | Branch / PR | Dependencies green? |
|---|---|---|---|
| `RE0` | `merged` | [#10](https://github.com/mbuckaway/sagemcom-cli-rs/pull/10) (squash `a6443af`, branch deleted) | `yes` (no dependency) |
| `RE1` | `merged` | [#13](https://github.com/mbuckaway/sagemcom-cli-rs/pull/13) (squash `69f6977`, branch deleted) | `yes` (`RE0`) |
| `RE2` | `merged` | [#16](https://github.com/mbuckaway/sagemcom-cli-rs/pull/16) (squash `ed6da96`, branch deleted) | `yes` (`RE1`) |
| `RE3` | `merged` | [#18](https://github.com/mbuckaway/sagemcom-cli-rs/pull/18) (squash `a239490`, branch deleted) | `yes` (`RE1`, `RE2`) |
| `RE4` | `merged` | [#20](https://github.com/mbuckaway/sagemcom-cli-rs/pull/20) (squash `1ef5370`, branch deleted) | `yes` (`RE3`) |
| `RE5` | `merged` | [#21](https://github.com/mbuckaway/sagemcom-cli-rs/pull/21) (squash `89c878a`, branch deleted) | `yes` (`RE1`, `RE3`) |
| `RE6` | `merged` | [#22](https://github.com/mbuckaway/sagemcom-cli-rs/pull/22) (squash `47acebf`, branch deleted) | `yes` (`RE0`) |
| `RE7` | `merged` | [#23](https://github.com/mbuckaway/sagemcom-cli-rs/pull/23) (squash `66007db`, branch deleted) | `yes` (`RE3`, `RE4`, `RE6`) |
| `RE8` | `merged` | [#24](https://github.com/mbuckaway/sagemcom-cli-rs/pull/24) (squash `07a8cdf`, branch deleted) | `yes` (`RE7`) |
| `RE9` | `merged` | [#29](https://github.com/mbuckaway/sagemcom-cli-rs/pull/29) (squash `072a823`, branch deleted) | `yes` (`RE6`, `RE12`) |
| `RE10` | `merged` | [#26](https://github.com/mbuckaway/sagemcom-cli-rs/pull/26) (squash `3613238`, branch deleted) | `yes` (`RE0`) |
| `RE11` | `merged` | [#27](https://github.com/mbuckaway/sagemcom-cli-rs/pull/27) (squash `e0c7bfd`, branch deleted) | `yes` (`RE3`, `RE4`, `RE10`) |
| `RE12` | `merged` | [#28](https://github.com/mbuckaway/sagemcom-cli-rs/pull/28) (squash `c3de00b`, branch deleted) | `yes` (`RE11`) |
| `RE13` | `blocked` | [#30](https://github.com/mbuckaway/sagemcom-cli-rs/pull/30) (squash `b9df370`, P1 merged; P2 `BLOCKING: operator install targets unavailable`) | `yes` (`RE9`, `RE11`, `RE12`) |
| `RE14` | `merged (audit NOT GREEN)` | [#31](https://github.com/mbuckaway/sagemcom-cli-rs/pull/31) (squash `82beb2e`, branch deleted) | `yes` (`RE1`–`RE13.P1`; five open blockers: REST, PortMapping, live reboot, RE13.P2, Kani) |
| `RE15` | `blocked (P2 dry run unexecuted)` | [#32](https://github.com/mbuckaway/sagemcom-cli-rs/pull/32) (squash `f0df99a`, branch deleted) | `yes` (`RE0`–`RE14`; the RE14 audit lists every named blocker) |

Post-merge corrections: [#25](https://github.com/mbuckaway/sagemcom-cli-rs/pull/25) (RE8 audit findings).

Status vocabulary: `pending` → `in-progress` → `merged` (PR squash-merged, branch deleted) or
`blocked` (a `BLOCKING:` line is open on the epic). A status advances only when the phase Exit gate
passes; a task is done only when its acceptance is demonstrated in the owning PR and the parity row
it cites is promoted in that same PR (`PARITY.md` §2.3, §8 item 9).

---

## Dependency table

| Prompt | Epic | Phase(s) | Owns | Tasks | Depends on |
|---|---|---|---|---|---|
| `00-RE0-walking-skeleton.md` | `RE0` | P0, P1, P2 | workspace; `transport.rs`, `auth.rs` (SHA512), `client.rs` (login/get); `sagemcom-cli` root; CI skeleton | RT01–RT19 | — |
| `01-RE1-request-pipeline.md` | `RE1` | P1, P2 | `transport.rs`, `action.rs` envelope, `errors.rs`, `session.rs`, `retry.rs` | RT20–RT27 | `RE0` |
| `02-RE2-auth-and-rest.md` | `RE2` | P1, P2 | `auth.rs`, REST login/cookie map, `ApiMode::AUTO` | RT28–RT34 | `RE1` |
| `03-RE3-values-and-models.md` | `RE3` | P1, P2 | `client.rs` value methods, `models.rs`, decamelize | RT35–RT45 | `RE1`, `RE2` |
| `04-RE4-actions-logs-wan.md` | `RE4` | P1, P2 | `client.rs` logs/reboot/speed test/`get_wan_status`; `models.rs::WanStatus` | RT46–RT52 | `RE3` |
| `05-RE5-action-primitive-public-api.md` | `RE5` | P1, P2 | `action.rs` primitive, `lib.rs` public surface, crate README | RT53–RT59 | `RE1`, `RE3` |
| `06-RE6-cli-framework.md` | `RE6` | P1, P2 | `cli.rs`, `config.rs`, `output.rs`, `exit.rs`, `cache.rs` | RT60–RT66 | `RE0` |
| `07-RE7-cli-read-surface.md` | `RE7` | P1, P2, P3 | `commands.rs` read leaves; `commands`/`paths` | RT67–RT79 | `RE3`, `RE4`, `RE6` |
| `08-RE8-cli-writes.md` | `RE8` | P1, P2, P3 | `commands.rs` write leaves; `system reboot` (operator-only live) | RT80–RT89 | `RE7` |
| `09-RE9-daemon-cli.md` | `RE9` | P1 | `daemon_client.rs`; `sagemcom daemon` group | RT90–RT94 | `RE6`, `RE12` |
| `10-RE10-daemon-ladder-inputs.md` | `RE10` | P1, P2 | daemon `config.rs`, `probes.rs`, `ladder.rs` | RT95–RT100 | `RE0` |
| `11-RE11-daemon-runtime-policy.md` | `RE11` | P1, P2 | daemon `main.rs` loop, re-login, `policy.rs`, reboot actuator | RT101–RT107 | `RE3`, `RE4`, `RE10` |
| `12-RE12-control-plane.md` | `RE12` | P1, P2 | `control.rs`, `state.rs` | RT108–RT114 | `RE11` |
| `13-RE13-service-packaging.md` | `RE13` | P1, P2 | `service.rs`, the `packaging/*.in` templates and goldens | RT115–RT117 | `RE9`, `RE11`, `RE12` |
| `14-RE14-parity-cutover.md` | `RE14` | P1, P2 | `fixtures/`, `scripts/fixtures-verify.sh`, `scripts/parity-tests-verify.sh`, the ledger and audit | RT118–RT122 | `RE1`–`RE13.P1` |
| `15-RE15-release-and-docs.md` | `RE15` | P1, P2 | `.github/workflows/`, release scripts, `CI-AND-RELEASE.md`, runbooks, README | RT123–RT126 | `RE0`–`RE14` |

**Sequencing rule.** Dependencies are honored strictly. `RE9` runs after `RE12.P2` despite its lower
number (the plan's dependency table overrides numbering). `RE14` starts only when its feeder epics
are green. A dependency cycle is resolved in an explicit gate-core pass, never by weakening a gate.

**Phase-0 entry condition for `RE1`–`RE15`.** Before starting, verify `docs/spikes/00-index.md`
exists and records `PASS` or `BLOCKING` for all seven probes (`01-toolchain.md` …
`07-fixture-manifest.md`). If it is missing or a probe has no recorded result, stop with
`BLOCKING: Phase-0 spike record incomplete — record the missing probe or obtain the decision.`
Do not fabricate a pass.

---

## ID namespace (frozen)

| Prefix | Meaning | Owner document |
|---|---|---|
| `REn` | Epic (operator outcome) | `PROJECTPLAN.md` §2.1 |
| `REn.Pm` | Phase inside an epic | `PROJECTPLAN.md` §3 |
| `RTnn` | Task (atomic writer unit) | `PROJECTPLAN.md` §4 (owner per task) |
| `RFR-n` | Port functional requirement (trace layer) | `PROJECTPLAN.md` §4.0 |
| `M0`–`M10` | Milestone | `PROJECTPLAN.md` §7 |
| `R-n` | Risk register entry | `PROJECTPLAN.md` §6 |
| `RD-n` | Recorded divergence | `PARITY.md` §7.1 |
| `ADR-nnn` | Architecture decision | `ARCHITECTURE.md` §9 |
| `C-n` | Architecture hard constraint | `ARCHITECTURE.md` §2 |
| row key | Leading symbol/command of a `PARITY.md` contract cell | `PARITY.md` §3–§6 |
| `RS-n` | Vendored Rust standard rule | `CODINGSTANDARDS-RUST.md` |

IDs are frozen. A new task appends the next free `RTnn`; a new trace appends the next free `RFR-n`.
A late addition to an existing epic uses a letter suffix (`RT04A`) and records "letter-suffixed
addendum — no existing id was renumbered" in the sheet. No ID is renumbered, aliased, or redefined
outside its owner document. Every `RTnn` maps to at least one `RFR-n` and exactly one parent epic.
