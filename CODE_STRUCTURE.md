# CODE_STRUCTURE.md — sagemcom-cli-rs

The structural contract: crate boundaries, the one-way dependency rule, and build order. Generated
in full by the plan-create `DESIGN.md`; this is the initial skeleton.

## Workspace layout

```
crates/
  sagemcom-api/       lib — async Sagemcom/XMO client: transport (reqwest), auth (md5/sha512/rest),
                      models (serde), errors (thiserror), session, ApiMode auto-detect, typed
                      methods + the low-level action primitive, get_wan_status().
  sagemcom-config/    lib — the one config.toml schema, loader, validator, saver, platform paths
                      and the Local Network grant record that both binaries share.
  sagemcom-cli/       lib + bin `sagemcom` — clap commands, output renderer, exit codes, config,
                      session cache, `sagemcom daemon` control-plane client. The lib exposes only
                      `daemon_client` so the integration suite can build the UDS client.
  sagemcom-daemon/    bin `sagemcom-daemon` — connectivity ladder + modem reboot + local axum
                      control plane over a Unix socket + launchd/systemd install.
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
