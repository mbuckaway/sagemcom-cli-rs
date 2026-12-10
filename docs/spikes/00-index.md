# RE0.P0 probe index

The RE0.P0 de-risk gate needs seven probe records. This index tracks each record and its status.

A probe is `PASS` only when its file records the command and the observed result. A probe is
`BLOCKING` when its result stops the task it de-risks. A probe is `pending` before it runs. No probe
takes `PASS` from a memo or a decision.

## Probe status

| Probe | Probe file | Status |
|---|---|---|
| `01-toolchain` | [`01-toolchain.md`](01-toolchain.md) | `PASS` |
| `02-axum-uds` | [`02-axum-uds.md`](02-axum-uds.md) | `PASS` |
| `03-pyhumps` | [`03-pyhumps.md`](03-pyhumps.md) | `PASS` |
| `04-floats` | [`04-floats.md`](04-floats.md) | `PASS` |
| `05-xpaths-provenance` | [`05-xpaths-provenance.md`](05-xpaths-provenance.md) | `PASS` |
| `06-reboot-dry-run` | [`06-reboot-dry-run.md`](06-reboot-dry-run.md) | `PASS` |
| `07-fixture-manifest` | [`07-fixture-manifest.md`](07-fixture-manifest.md) | `PASS` |

`01-toolchain` passed on 2026-12-06. rustc 1.100.1 built, formatted and linted a three-crate
edition-2024 workspace. `cargo hack` accepted MSRV 1.88. `02-axum-uds`, `03-pyhumps`, `04-floats`,
`06-reboot-dry-run` and `07-fixture-manifest` each record a pass and a `Blocking | none` field.
`05-xpaths-provenance` passes on the decision that matters to RE0 — do not bundle the asset, ship
`paths` as a named exclusion — and records a residual `BLOCKING:` for the optional bundle step only;
that residual is carried in `PARITY.md` §7.3 and does not gate RT77 or RE0.P0.

## Carried kickoff decisions (not probes)

The kickoff recorded four analysed decisions in [`phase-0-de-risk.md`](phase-0-de-risk.md). These
four entries are decisions. They are not probe results, they do not set a probe status, and they do
not replace a probe record.

- **SPIKE-1 — CLI↔daemon control plane: REST vs gRPC.** The CLI and the daemon use REST (`axum`)
  over a Unix domain socket. gRPC is rejected. See
  [`phase-0-de-risk.md` SPIKE-1](phase-0-de-risk.md).
- **SPIKE-2 — unprivileged service packaging.** The service runs at user level by default on macOS
  and Linux. The logout caveat is documented, and a root service is opt-in. See
  [`phase-0-de-risk.md` SPIKE-2](phase-0-de-risk.md).
- **SPIKE-3 — operator-only live acceptance.** Only the operator runs the live reboot acceptance
  test. Agent tests mock the reboot. See [`phase-0-de-risk.md` SPIKE-3](phase-0-de-risk.md).
- **SPIKE-4 — digest and nonce.** `cnonce = randrange(0, 500000)`, and `MD5_NONCE` reuses
  `_current_nonce`. The earlier `0..UINT_MAX` claim is refuted. See
  [`phase-0-de-risk.md` SPIKE-4](phase-0-de-risk.md).

## Preserved context notes

These facts are still true and stay in the index.

- The host toolchain is rustc/cargo 1.100.1, recorded in [`GROUND.md`](../GROUND.md). Probe
  `01-toolchain` observed the same stable version.
- `fixtures/python-sagemcom-api/` holds the 90 committed fixtures (11 oracle-copied, 78 synthesized,
  1 live-readonly; re-derived in RE14). The pins are in [`PINS.md`](../PINS.md).
- `fixtures/python-sagemcom-api/manifest.json` exists and records the 90 fixtures. Probe
  `07-fixture-manifest` drafted it; `scripts/fixtures-verify.sh` verifies it offline.
- The seven probe files are a RE0.P0 deliverable ([`PROJECTPLAN.md`](../PROJECTPLAN.md) RE0.P0).
  This index only tracks them.
