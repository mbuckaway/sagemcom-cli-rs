# GROUND — plan-create Phase 0 (ground truth)

Recorded 2026-12-05 by the main session (Migration Lead).

## Source (the behavior oracles)
- **python-sagemcom-api** — `vendor/python-sagemcom-api` @ tag `v1.6.0` =
  `3759c4c7c9d17a7d104587655f59173128aa16d1` (MIT).
- **saltrouter-cli** — `vendor/saltrouter-cli` @ `2a1303c0e5c1b9fd779a87623be5ab954aae6255` (MIT, no
  tags).
- Pin table, re-fetch/drift and fixture-capture procedure: `docs/PINS.md`.

## Target
- Repo: `mbuckaway/sagemcom-cli-rs` — **public** (Phase 0 made it public, superseding the plan's
  private default, so free-plan branch protection works; PR-required `main`). The decision change is
  recorded in `docs/REVIEW-FINDINGS.md`.
- Workspace (planned): `crates/sagemcom-api` (lib), `crates/sagemcom-cli` (bin `sagemcom`),
  `crates/sagemcom-daemon` (bin `sagemcom-daemon`).
- Platforms: macOS (ARM only) + Linux (ARM and x86).
- Rust: edition 2024, `resolver = "3"`, virtual-root workspace + `crates/*`.

## Toolchain (host)
- rustc/cargo 1.100.1, Python 3.15.2, `uv`, `gh`, `jq`.

## Hard rule
- The agent never reboots the modem. Live reboots are operator-only (`AGENTS.md`; plan Decision 8).

## Fixtures
- `fixtures/python-sagemcom-api/` — 11 frozen JSON fixtures (MIT test data).
