# REVIEW-FINDINGS.md — adversarial review of the plan-create doc set

Round: post-generation adversarial review (2026-12-06), three reviewers — cross-doc consistency /
build-gate, parity-coverage / security / never-reboot-hard-rule, and a completeness critic. Surface:
everything under `docs/` plus the source plan.

Reconciliation pass: 2026-12-06 (same round). The decided items are applied inline; this register is
the current state, not a pre-edit snapshot.

## Verdict
- **Structure complete:** 16 epics × (12-section sheet + execution prompt), **127 tasks** (126 + the
  letter-suffixed `RT11A`), 75 `RFR` entries, **156 parity oracle rows** + 40 daemon self-spec rows
  (+1 explicitly non-oracle CLI TLS row); WBS-100% verified; the parity gate is honestly **CLOSED**
  (0 `match`).
- **Cross-document drift is reconciled** for every item in the decision set below. One item remains
  `OPEN:` because it was not in this pass's decision set (`publish = false`); the
  `Session.request_id` item is closed below. Neither is silently deferred.
- The former **P0 merge-gate** conflict is resolved: `CI-AND-RELEASE.md` remains the authority and
  `PROJECTPLAN.md` / `DESIGN.md` / `PARITY.md` now carry the same gate definition (unit-only merge
  gate; functional/integration local release gates).

## Dispositions

### Created in this change
- `docs/REVIEW-FINDINGS.md` (this file) — was a P0-Missing required output.
- `docs/LICENSING.md` — was a P1-Missing required deliverable (MIT notices + `gui_xpaths.json`
  provenance).
- `docs/spikes/00-index.md` — was a P1-Missing artifact (maps the 4 recorded SPIKEs to the 7 RE0.P0
  probes; flags `07-fixture-manifest.md` as OPEN).

### Edited inline (reconciled in this pass)

**Gate definition and coverage**
- `PROJECTPLAN.md:1532–1540` — §5.1 coverage is `--branch` + `branches.percent ≥ 90`; added the
  merge-gate vs release-gate rule (`-P unit` in CI; functional/integration local release gates).
- `PROJECTPLAN.md:1553–1557` — §5.2 gate list now runs `nextest -P unit`, adds `cargo test --doc`,
  and names `scripts/parity-tests-verify.sh`.
- `DESIGN.md:1044–1048` — §15.3 amended to unit-only CI, branch coverage, doctest.
- `PARITY.md:194` — §2.3 `match` may name a `-P unit` test **or** a `-P functional`/`-P integration`
  local-release-gate test.
- `CI-AND-RELEASE.md:293–307` — §4.9 no longer records a `DESIGN.md` conflict; §13 (`:953–957`) is
  now `Resolved — test-category schedule` (unit-only merge gate).
- `PROJECTPLAN.md:1450` — RT123 owns `scripts/parity-tests-verify.sh`; `CI-AND-RELEASE.md:286`
  records the same owner.

**Coverage metric**
- `PROJECTPLAN.md:1532` and `DESIGN.md:1046` — replaced `--fail-under-regions` with
  `--branch` + the `branches.percent ≥ 90` assert; `CI-AND-RELEASE.md` §4.5 already used it.

**Invented host verbs**
- `PROJECTPLAN.md:1121` — RT71 now implements only `host show IDENT`.
- `epic-task-sheets/07-RE7-cli-read-surface.md:96,100,223` — `host show` only; RFR row fixed.
- `DESIGN.md:807` — `host` leaves are `show, rename, set-type, forget`.
- `execution-prompts/07-RE7-cli-read-surface.md:56` — `host show`.

**API `logout()` ownership**
- `PROJECTPLAN.md:574,756` — RFR-1 now lists RT13, RT18, RT32; RT13 owns
  `Client::logout` / `api_logout_legacy`.
- `epic-task-sheets/00-RE0-walking-skeleton.md:267–281,377` — RT13 build and RFR-trace updated.
- `PARITY.md:233` — the `logout` row names the legacy/REST owners.

**Reboot-cap caveat**
- `DESIGN.md:637` — §10.3 states the cap is in-memory and **per daemon lifetime**.
- `runbooks/daemon-install.md:28–34,251–257` — absolute "12 per rolling 24 h" removed; caveat stated.
- `ARCHITECTURE.md:83` and `PROJECTPLAN.md:1627` — qualified "per daemon lifetime".

**Byte tiers on unproven float rows**
- `PARITY.md:350` (`set`), `:351` (`add`), `:353` (`rpc` command), `:376` (`host show`),
  `:483` (`-o json`), `:485` (`jsonl`) — downgraded `byte` → `semantic` with "float repr unproven
  (RT04 corpus); promote after the corpus passes". The raw-action `rpc` primitive (`:525`) stays
  `byte`: its contract is the action shape, not a float-bearing value.

**Control-plane bodies and `config set`**
- `DESIGN.md:755–785` — added the `POST /v1/check` result body, the partial `PUT /v1/config`
  object shape, the 202 reboot response, and the 200-then-unlink stop response.
- `DESIGN.md:829` — `daemon config set KEY VALUE` grammar (dotted `section.key`, type-coerced).

**TLS flags**
- `DESIGN.md:807–816,914` — `--ca-cert <path>` / `--insecure` added to the global flags and
  `cli.toml [tls]`.
- `PROJECTPLAN.md:744,611` — new task RT11A plus its RFR-38 trace.
- `PARITY.md:502–507` — distinct target-only CLI TLS row (excluded from the 156 oracle total).
- `epic-task-sheets/00-RE0-walking-skeleton.md:236–250`; `execution-prompts/00-RE0-walking-skeleton.md:118`.

**Doctest**
- `CI-AND-RELEASE.md:195` and `:889` — `cargo test --doc --workspace --locked` added to the `docs`
  job and the local gate.

**Metadata and consistency**
- `PARITY.md:346,929` — `gui_xpaths.json` count `3,421` → `3,419`.
- `PROJECTPLAN.md:1260` and `epic-task-sheets/10-RE10-daemon-ladder-inputs.md:37` — `13 fields` →
  `11 fields` + separate unknown-key/password-source validation rows.
- `PARITY.md:360` — `wan` field `link_up_s` → `last_change_secs`.
- `docs/architecture/fig-07-control-plane.mmd:35` — `/v1/reboot` response `202 or 200 JSON` → `202 JSON`.
- `PROJECTPLAN.md:788,1000,1330,1418`; RE0/RE4/RE11/RE14 sheets; `00-README.md:15` — `PINS.md §5.x`
  citations replaced with `PARITY.md §5.4–§5.7`.
- `runbooks/daemon-install.md:28–34` — rules 4 and 5 no longer contradict: the operator installs and
  starts; an agent may inspect config but never start a rebooting ladder.
- `PROJECTPLAN.md:508`; `epic-task-sheets/14-RE14-parity-cutover.md:29`;
  `execution-prompts/14-RE14-parity-cutover.md:65` — "mostly green" → "every feeder green".
- `source-inventory.md:51–74` — the four model field sets are enumerated (`Device` 37,
  `DeviceInfo` 37, `PortMapping` 19, `SpeedTestResult` 6).
- `ARCHITECTURE.md:80` — "session id never plaintext" scoped to password/auth-key; session id/nonce
  live only in the 0600 cache and the oracle-parity `login` output.
- `DESIGN.md:560,709` and `PARITY.md:790` — `control.socket_path` parent must be 0700 and
  daemon-uid-owned (created 0700 if missing) before bind.
- `DESIGN.md:853` and `PARITY.md:475` — `system logs --save` writes mode 0600 and passes the
  redaction pass.
- Task-count references (`PROJECTPLAN.md:26,1486,1502,1695`; `docs/README.md:13`) — 126 → 127, with
  RT11A as the addition.

### Closed since this review
- **`Session.request_id: u32` vs the oracle's `-1` after logout — CLOSED.** The merged
  `SessionState.request_id` is `i64` and stores the `-1` logout sentinel, so `Client::is_logged_in`
  tests `id > 0`; `DESIGN.md` §12.7 and `PARITY.md` §3.2 `session state` agree. Evidence:
  `client.py:96-98,583-585`; `crates/sagemcom-api/src/session.rs`.

### OPEN (not in this pass's decision set)
- **`publish = false` scope.** `DESIGN.md` §1 and `PROJECTPLAN.md` RT08 must agree on whether it is
  on the API crate only or all three members. Owner: workspace/CI owner.

### BLOCKING
None new. The seven carried `BLOCKING:` contracts in `PARITY.md` §7.3 (REST hardware, two
fixture-less models, WanStatus xpath set, float corpus, `gui_xpaths.json` provenance, pyhumps
acronyms, live reboot) remain the plan's real external blockers and are unchanged by this pass.

## Over-engineering check
None beyond the recorded OPENs. The set keeps one primitive + policy flags, a single `commands`
module, a static plist template (no `plist` crate), REST (not gRPC), and the mandated three-crate
workspace. The TLS flags reuse the existing `reqwest`/rustls builder; RT11A adds no new layer.

## Implementation Plan check
`PROJECTPLAN.md` carries 16 epics / 34 phases / 127 tasks with Owner + Exit and WBS-100%. The former
P0 merge-gate conflict is resolved, so RE15 no longer waits on that decision.

## Confidence
≈ 92% — the doc structure is complete, the gate is honestly closed, and the decided cross-doc
reconciliations are applied. The one remaining `OPEN:` item is narrow and owner-assigned; resolving
it lifts this above 95%.

## Epic reviews

Post-merge audits of the implemented epics. Each entry records the findings and where they were
fixed.

### RE6 (47acebf)

The RE6 audit found nine defects; all are fixed in RE7 Phase 0 (this PR).

- **M1 — error envelope `type`/`message`/`code`.** The stderr envelope carries `type` `auth`/`router`,
  the message, and the `code`/`xpath` extras with the raw router description.
- **M2 — logout failure path.** A failed `logOut` is swallowed, the cache is cleared first, and
  `{"ok":true}` exits 0, matching `client.py:237-243`.
- **M3 — cache `expect`.** The production `expect` in the cache path is removed.
- **M4 — stale renderer citations.** `PARITY.md` §4.4 cited the deleted `render_json` and a
  `render_pretty` that never existed; both rows now cite `output.rs::render`.
- **M5 — stale status board and RE6 sheet.** RE6 still read `in-progress` / `PR pending` after the
  merge; both now record `merged` at `47acebf`.
- **M6 — missing register sections.** This file and `rust-review-findings.md` had no RE6 entry; both
  are added in this PR.
- **M7 — DESIGN `is_logged_in` sentence.** `session id != 0` is corrected to `> 0`, with the `-1`
  logout sentinel as the reason.
- **M8 — README/AGENTS staleness.** README still described the walking skeleton and "no `-o`
  selector"; AGENTS still said "once generated". Both are corrected.
- **M9 — fake-modem single-fixture harness.** The functional suite could exercise only one `getValue`
  reply; the harness now maps a reply per xpath and keeps the fallback.
