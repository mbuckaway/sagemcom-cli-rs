# sagemcom-cli-rs

Native, async Rust tooling for the Sagemcom F@st modem ("XMO JSON API"): a library crate
(`sagemcom-api`), a CLI (`sagemcom`), and a connectivity-monitoring daemon (`sagemcom-daemon`).

A port of [`python-sagemcom-api`](https://github.com/iMicknl/python-sagemcom-api) and
[`saltrouter-cli`](https://github.com/Flurin17/saltrouter-cli), parity-tested against both.

> **Status: documentation-first kickoff.** The plan-create doc set in `docs/` is generated and
> reviewed before implementation. See `docs/PROJECTPLAN.md` (once generated) for the epic plan.

## Layout

- `crates/sagemcom-api` — the async API library (internal workspace crate, not published).
- `crates/sagemcom-cli` — the `sagemcom` CLI.
- `crates/sagemcom-daemon` — the connectivity monitor + local control plane (`sagemcom-daemon`).

## Build

```sh
cargo build --locked
cargo nextest run -P unit --locked
```

## Licence

MIT — see [`LICENSE`](LICENSE).
