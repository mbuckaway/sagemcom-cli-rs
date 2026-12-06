# Phase-0 de-risk spikes (recorded)

Docs-first kickoff: probes are recorded as analysed decisions, not executed live (no agent modem
access; the live reboot is operator-only). Each entry: probed / result / decision.

## SPIKE-1 — CLI↔daemon control plane: REST vs gRPC
- **Probed:** `axum` REST over a Unix domain socket vs `tonic` gRPC over UDS.
- **Result:** both are feasible (axum 0.8 serves a `tokio::net::UnixListener` directly; tonic can serve
  over UDS and mount into axum). gRPC needs `.proto` + `tonic-build`/`prost-build` codegen + HTTP/2 +
  generated stubs; REST needs only axum (the org REST standard). JSON verbosity is irrelevant on
  localhost.
- **Decision:** **REST (axum) over UDS**; gRPC rejected. See `docs/DESIGN.md` (control plane).

## SPIKE-2 — Unprivileged service packaging (macOS ARM + Linux ARM/x86)
- **Probed:** macOS LaunchAgent vs LaunchDaemon; Linux `systemd --user` + linger.
- **Result:** LaunchAgent / `systemd --user` run unprivileged but **stop at logout**; true 24/7 needs a
  root LaunchDaemon / system-level unit (+ `loginctl enable-linger`).
- **Decision:** user-level by default (no root) with the logout caveat documented; root service opt-in.

## SPIKE-3 — Live reboot acceptance (operator-only)
- **Probed:** how to prove the reboot works without the agent rebooting.
- **Result:** only a real reboot proves it, and it is inherently disruptive; no fixture/mock can.
- **Decision:** **operator-only** procedure (`docs/runbooks/live-acceptance.md`); agent tests mock the
  reboot; the started daemon is the only automatic rebooter.

## SPIKE-4 — Digest/nonce (source-verified)
- **Probed:** python-sagemcom-api envelope `cnonce` + `MD5_NONCE` nonce source.
- **Result:** `cnonce = randrange(0, 500000)` (`vendor/python-sagemcom-api/sagemcom_api/client.py:151-153`);
  `MD5_NONCE` reuses `_current_nonce`; the `UINT_MAX` branch runs only when it is `None`
  (`client.py:165`).
- **Decision:** recorded in `docs/source-inventory.md`; the earlier `0..UINT_MAX` claim is refuted.
