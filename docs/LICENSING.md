# Licensing & attribution

`sagemcom-cli-rs` is MIT (see [`LICENSE`](../LICENSE), © 2026 Mark Buckaway). It is a Rust
reimplementation of two MIT-licensed Python projects used as behavior oracles (not copied source):

- **python-sagemcom-api** — MIT, © 2021 Mick Vleeshouwer.
  https://github.com/iMicknl/python-sagemcom-api (pinned `v1.6.0` = `3759c4c`). Vendored in `vendor/`
  (git-ignored) for analysis only.
- **saltrouter-cli** — MIT, © 2026 Flurin. https://github.com/Flurin17/saltrouter-cli (pinned
  `2a1303c`). Vendored in `vendor/` (git-ignored) for analysis only.

The frozen test fixtures under `fixtures/python-sagemcom-api/` are MIT test data from
python-sagemcom-api; the MIT notice above is reproduced for them.

## `gui_xpaths.json` provenance (open risk)

saltrouter-cli ships `src/saltrouter_cli/data/gui_xpaths.json` (368,674 bytes, 3,419 entries) derived
from Sagemcom firmware GUI JavaScript. Flurin's MIT licence does not necessarily cover that derived
data. **Do not bundle it** into this repo until a provenance/licensing assessment clears it. The
`paths` command's data asset is therefore a named exclusion pending that assessment (see
[`PARITY.md`](PARITY.md) §7.2).

## Rust dependencies

Rust crates keep their own licences; `cargo deny check licenses` enforces the allow-list
([`CI-AND-RELEASE.md`](CI-AND-RELEASE.md)).
