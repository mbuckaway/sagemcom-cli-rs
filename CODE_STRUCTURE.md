# CODE_STRUCTURE.md — sagemcom-cli-rs

The structural contract: crate boundaries, the one-way dependency rule, and build order. Kept in
step with the plan-create `DESIGN.md`.

## Workspace layout

```
crates/
  sagemcom-api/       lib — async Sagemcom/XMO client: transport (reqwest), auth (md5/sha512/rest),
                      models (serde), errors (thiserror), session, ApiMode auto-detect, typed
                      methods + the low-level action primitive, get_wan_status().
  sagemcom-config/    lib — the one config.toml schema, loader, validator, atomic saver, dotted-key
                      store, migrator, platform paths and the Local Network grant record that both
                      binaries share.
  sagemcom-cli/       lib + bin `sagemcom` — clap commands, the `config` group, output renderer, exit
                      codes, session cache, `sagemcom daemon` control-plane client. The lib exposes
                      only `daemon_client` so the integration suite can build the UDS client.
  sagemcom-daemon/    bin `sagemcom-daemon` — the startup gate + connectivity ladder + modem reboot
                      + local axum control plane over a Unix socket + launchd/systemd install.
```

## One-way dependency rule

```
sagemcom-api        <- no internal dependency
sagemcom-config     <- no internal dependency
sagemcom-cli        -> sagemcom-api, sagemcom-config
sagemcom-daemon     -> sagemcom-api, sagemcom-config
```

The API and config crates are consumed by both binaries; neither binary depends on the other.

## Build order

`crates/sagemcom-config` and `crates/sagemcom-api` → `crates/sagemcom-cli` →
`crates/sagemcom-daemon`, each by a sequential `tdd-rust-writer` agent.
