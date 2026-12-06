# Phase-0 spike index

The RE0.P0 de-risk gate expects seven probes (`01-toolchain.md` … `07-fixture-manifest.md`) with a
status table. This kickoff recorded four analysed decisions in
[`phase-0-de-risk.md`](phase-0-de-risk.md); the mapping:

| RE0.P0 probe | Evidence in this kickoff | Status |
|---|---|---|
| `01-toolchain` | host `rustc`/`cargo` 1.100.1 in [`GROUND.md`](../GROUND.md) | PASS (recorded) |
| `02-modem-fixtures` | `fixtures/python-sagemcom-api/` (11) + [`PINS.md`](../PINS.md) | PASS (recorded) |
| `03-control-plane` | SPIKE-1 (REST vs gRPC) | PASS (decided) |
| `04-service-packaging` | SPIKE-2 (launchd / systemd) | PASS (decided) |
| `05-live-acceptance` | SPIKE-3 (operator-only) | PASS (decided) |
| `06-digest` | SPIKE-4 (`cnonce` verified) | PASS (recorded) |
| `07-fixture-manifest` | not yet created | **OPEN** — first RE0.P0 task |

The seven per-probe files are a RE0.P0 deliverable ([`PROJECTPLAN.md`](../PROJECTPLAN.md) RE0.P0). This
index records the kickoff's four decisions and flags the missing fixture manifest.
