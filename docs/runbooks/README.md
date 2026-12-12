# Runbooks

Operator procedures for `sagemcom-cli-rs`. The pipeline design behind them is in
[`../CI-AND-RELEASE.md`](../CI-AND-RELEASE.md) §6 through §8.

- [`release.md`](release.md) — set the signing material, rehearse, accept, tag, and verify a release.
- [`updating.md`](updating.md) — install and update with the Homebrew cask or the apt repository.
- [`apt-repo.md`](apt-repo.md) — the GitHub Pages apt archive: layout, signing, rebuild, key rotation.
- [`daemon-install.md`](daemon-install.md) — install, verify, and remove the `sagemcom-daemon` service.
- [`live-acceptance.md`](live-acceptance.md) — the operator-only reboot drill; optional, records no release state.

No agent may run the live reboot acceptance or push a release tag (`AGENTS.md`).
