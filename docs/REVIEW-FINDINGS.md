# REVIEW-FINDINGS.md — adversarial review of the plan-create doc set

Round: post-generation adversarial review (2026-12-06), three reviewers — cross-doc consistency /
build-gate, parity-coverage / security / never-reboot-hard-rule, and a completeness critic. Surface:
everything under `docs/` plus the source plan.

## Verdict
- **Structure complete:** 16 epics × (12-section sheet + execution prompt), 126 tasks, 75 `RFR`
  entries, 156 parity oracle rows + 40 daemon self-spec rows; WBS-100% verified; the parity gate is
  honestly **CLOSED** (0 `match`).
- **Cross-document drift exists** across the large docs. Every finding is recorded below with a
  disposition. The **P0 merge-gate definition** is recorded as `OPEN:` with an owner.

## Dispositions

### Created in this change
- `docs/REVIEW-FINDINGS.md` (this file) — was a P0-Missing required output.
- `docs/LICENSING.md` — was a P1-Missing required deliverable (MIT notices + `gui_xpaths.json`
  provenance).
- `docs/spikes/00-index.md` — was a P1-Missing artifact (maps the 4 recorded SPIKEs to the 7 RE0.P0
  probes; flags `07-fixture-manifest.md` as OPEN).

### OPEN (recorded; exact fix + owner) — no silent deferral
- **P0 merge gate:** `CI-AND-RELEASE.md` is the authority (unit-only merge gate; functional/integration
  are local release gates). Amend `PROJECTPLAN.md §5.2`, `DESIGN.md §15.3`, and `PARITY.md §2.6`
  (`match` = in-gate **or** release-gate test). Owner: first task of RE15.
- **Coverage metric:** standardize on `--branch` + `branches.percent ≥ 90` (CI-AND-RELEASE + every
  sheet already); fix `DESIGN.md §15.3` + `PROJECTPLAN.md §5.1` (`--fail-under-regions`).
- **Invented `host list`/`host add`/`host delete`:** not in the oracle (only `show|rename|set-type|
  forget`). Remove from `PROJECTPLAN.md` RT71, the RE7 sheet, `DESIGN.md §12.1`.
- **API `logout()` ownership:** assign `Client::logout` + `api_logout_legacy` to a task and fix
  `RFR-1` (`PROJECTPLAN.md §4.0`).
- **Reboot-cap persistence:** the rolling 24 h cap is an in-memory `VecDeque` cleared on restart;
  persist it (state file) or state the caveat — and fix `DESIGN.md §10.3` + the install runbook's
  "12 per rolling 24 h" claim.
- **Byte tiers on unproven rows** (`-o json`, `jsonl`, `set`, `add`, `rpc`, `host show`): run the RT04
  float corpus or downgrade to `semantic` with the reason.
- **Control-plane bodies + `config set`:** add the JSON shape for `/v1/config`,`/v1/check`,
  `/v1/reboot`,`/v1/stop` and the `KEY VALUE` grammar to `DESIGN.md §11.2`.
- **TLS flags:** add `--ca-cert`/`--insecure` to the CLI global flags (`DESIGN.md §12.1/§12.6`), a task
  (RT11), and a `PARITY.md` row.
- **`Session.request_id: u32` vs "request id -1":** type it `i64` (or store the next id) and fix
  `DESIGN.md` + `PROJECTPLAN.md` RT30.
- **`publish = false`:** unify `DESIGN.md §1` (add it to the API crate) with `PROJECTPLAN.md` RT08.
- **`scripts/parity-tests-verify.sh`:** add an owner/task (fold into RT123) + fix
  `CI-AND-RELEASE.md §4.8`.
- **`cargo test --doc`:** add it to the CI `docs` job or drop the "in the gate" claim.
- **`PINS.md §5.x` citations:** replace with `PARITY.md §5.4–§5.7` (RT18/RT52/RT107/RT119).
- **`gui_xpaths.json` count:** 3,419 (fix `PARITY.md §4.2/§7.3`'s 3,421).
- **`daemon.toml` "13-field":** 11 fields + the two validation rows (fix `PROJECTPLAN.md` RT95 + the
  RE10 sheet).
- **`wan` field name:** pin `last_change_secs` (fix `PARITY.md`'s `link_up_s`).
- **`/v1/reboot` 202:** fix `docs/architecture/fig-07-control-plane.mmd` to "202 JSON".
- **Install-runbook self-contradiction:** clarify who may install/start the daemon (operator installs
  and starts; an agent may inspect config but never start a rebooting ladder).
- **RE14 "mostly green":** change to "every feeder green" to match its prompt.
- **Model field enumeration:** enumerate `Device`/`DeviceInfo`/`PortMapping`/`SpeedTestResult` fields
  in `source-inventory.md` (or record the deferral).
- **ARCHITECTURE §3 "session id never plaintext":** scope to password/auth-key; session id/nonce live
  only in the 0600 cache and the oracle-parity `login` output.
- **`control.socket_path` parent:** validate the parent is 0700 and daemon-uid-owned before bind.
- **`system logs --save`:** specify 0600 + the redaction policy.

### Edited inline
- `docs/GROUND.md` — records the repo is **public** (made public in Phase 0 so free-plan branch
  protection works), superseding the plan's "private" default.
- `docs/README.md` — full index of the doc set.

## Over-engineering check
None beyond the recorded OPENs. The set keeps one primitive + policy flags, a single `commands` module,
a static plist template (no `plist` crate), REST (not gRPC), and the mandated three-crate workspace.

## Implementation Plan check
`PROJECTPLAN.md` carries 16 epics / 34 phases / 126 tasks with Owner + Exit and WBS-100%. The P0
merge-gate OPEN must resolve before RE15.

## Confidence
≈ 85% — the doc **structure** is complete and the gate is honestly closed, but the listed P0/P1
cross-doc reconciliations are required before the set is implementation-ready without edits. The
`OPEN:` register is the precise remaining work; resolving the P0/P1 items lifts this above 90%.
