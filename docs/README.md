# docs/

Plan-create doc set for `sagemcom-cli-rs`.

Available now:

- [`ARCHITECTURE.md`](ARCHITECTURE.md) — target architecture: crates, planes, data flows,
  deployment, decisions.
- [`DESIGN.md`](DESIGN.md) — detailed design: runtime, wire contract, retry, daemon ladder,
  control plane, config schemas, testing, migration.
- [`architecture/`](architecture/) — Mermaid sources (`.mmd`) and rendered `.svg`/`.png`;
  indexed in `DESIGN.md` §0.
- [`GROUND.md`](GROUND.md) — ground truth.
- [`PINS.md`](PINS.md) — oracle pins and fixture-capture procedure.
- [`PARITY.md`](PARITY.md) — frozen-oracle parity matrix and cutover gate: the pin table, the
  byte/semantic rows for the API and CLI, the fixture capture-and-promotion procedure, and the
  daemon self-spec criterion.
- [`source-inventory.md`](source-inventory.md) — `file:line` fact base for both oracles.

Still to come in Phase 2: `PROJECTPLAN.md`, `CI-AND-RELEASE.md`, `runbooks/`,
`epic-task-sheets/`, `execution-prompts/`, `REVIEW-FINDINGS.md`.
