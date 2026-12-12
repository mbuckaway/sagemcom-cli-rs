# docs/

Plan-create doc set for `sagemcom-cli-rs`.

Available now:

- [`ARCHITECTURE.md`](ARCHITECTURE.md) — target architecture: crates, planes, data flows,
  deployment, decisions.
- [`DESIGN.md`](DESIGN.md) — detailed design: runtime, wire contract, retry, daemon ladder,
  control plane, config schemas, testing, migration.
- [`architecture/`](architecture/) — Mermaid sources (`.mmd`) and rendered `.svg`/`.png`;
  indexed in `DESIGN.md` §0.
- [`PROJECTPLAN.md`](PROJECTPLAN.md) — 16 epics / 34 phases / 127 tasks (RE0–RE15), WBS-100%,
  the RFR register, and TDD-worded exits.
- [`00-README.md`](00-README.md) — epic index + status board.
- [`epic-task-sheets/`](epic-task-sheets/) — one 12-section sheet per epic.
- [`execution-prompts/`](execution-prompts/) — one self-contained prompt per epic.
- [`PARITY.md`](PARITY.md) — frozen-oracle parity matrix and cutover gate (API + CLI + daemon
  self-spec).
- [`source-inventory.md`](source-inventory.md) — `file:line` fact base for both oracles.
- [`CI-AND-RELEASE.md`](CI-AND-RELEASE.md) — the merge gate, the workflow inventory, the
  tag-triggered release pipeline, daemon packaging, and the optional operator-only live reboot drill.
- [`runbooks/`](runbooks/) — operator procedures, indexed in
  [`runbooks/README.md`](runbooks/README.md): [`release.md`](runbooks/release.md),
  [`updating.md`](runbooks/updating.md), [`apt-repo.md`](runbooks/apt-repo.md),
  [`daemon-install.md`](runbooks/daemon-install.md),
  [`live-acceptance.md`](runbooks/live-acceptance.md).
- [`spikes/`](spikes/) — Phase-0 de-risk record + [`00-index.md`](spikes/00-index.md).
- [`LICENSING.md`](LICENSING.md) — MIT notices + `gui_xpaths.json` provenance risk.
- [`REVIEW-FINDINGS.md`](REVIEW-FINDINGS.md) — adversarial-review dispositions.
- [`GROUND.md`](GROUND.md) — ground truth.
- [`PINS.md`](PINS.md) — oracle pins and fixture-capture procedure.
