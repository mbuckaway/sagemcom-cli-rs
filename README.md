# sagemcom-cli-rs

Native, async Rust tooling for the Sagemcom F@st modem ("XMO JSON API"): a library crate
(`sagemcom-api`), a CLI (`sagemcom`), and a connectivity-monitoring daemon (`sagemcom-daemon`).

A port of [`python-sagemcom-api`](https://github.com/iMicknl/python-sagemcom-api) and
[`saltrouter-cli`](https://github.com/Flurin17/saltrouter-cli), parity-tested against both.

> **Status: RE14 merged at `82beb2e` (PR #31); the cutover audit is NOT GREEN — five blockers remain
> open (REST hardware evidence, PortMapping capture, the live reboot, the RE13.P2 operator install and
> the Kani lane). RE15 (release and docs) is delivered in PR #32 and is `blocked` on its release dry
> run: the signed pipeline needs the operator's Apple signing material, the minisign key and a tag.
> The daemon has config, probes, the pure ladder, the runtime loop/policy/mocked actuator, the
> Unix-socket control plane, the CLI daemon group and the user-service packaging
> (`install`/`uninstall`, plist and systemd templates).**
> The workspace builds, and the `sagemcom` CLI covers the oracle's 70-command surface: the flat
> reads (`get`, `tree`, `describe`, `commands`, `paths`, `status`, `info`, `hosts`, `wan`, `fiber`,
> `lan`, `dns`, `time`, `voice`, `usb`, `leds`),
> the group reads (`host show`, `wifi list/show/radios/clients/neighbors`,
> `dhcp leases/reservations`, `portfw list`, `dmz show`, `firewall show`, `ddns show`,
> `upnp show`, `diag arp/speedtest-results`, `system logs/accounts`), `login`/`logout`, five output
> formats (`json`, `pretty`, `jsonl`, `tsv`,
> `raw`), four-layer config resolution and the XDG session cache. RE8 added the write surface: the
> root writes (`set`, `add`, `delete`, `rpc`, `batch`), the group writes
> (`host rename/set-type/forget`, `wifi set/radio-set/wps/scan`, `dhcp reserve/unreserve/set`,
> `portfw add/rm/enable/disable`, `dmz set/off`, `firewall level/ping`, `ddns set`, `upnp on/off`,
> `diag ping/traceroute/nslookup/arping/dhcp-servers/speedtest`, `leds on/off`,
> `system reboot/factory-reset/password`), every destructive command behind `--yes` and
> `--dry-run`. The daemon (RE10–RE11) covers the strict `daemon.toml`, the secret loader and `init`,
> the local-link/TCP/site probes, the pure ladder `decide`, the monitor loop and the reboot actuator;
> RE12 added the Unix-socket control plane and RE9 the CLI daemon group. RE13 adds the user-service
> packaging. The live-modem reboot test is deferred until every epic is complete and the operator is
> onsite.

## Layout

- `crates/sagemcom-api` — the async API library (internal workspace crate, not published).
- `crates/sagemcom-cli` — the `sagemcom` CLI.
- `crates/sagemcom-daemon` — the connectivity monitor + local control plane (`sagemcom-daemon`).

## Prerequisites

- **Rust 1.100.1.** `rust-toolchain.toml` pins the channel, and `rustup` installs it on the first
  `cargo` command.
- **`cargo-nextest`.** The test profiles run under nextest.
- **Python 3** — only to re-run the probe scripts under `docs/spikes/`. The build and the test suite
  do not need Python.
- For the quality gate: `cargo-llvm-cov`, `cargo-deny`, `cargo-audit`, `cargo-machete`, `cargo-hack`
  and `jq`. Coverage runs on the `nightly-2026-11-05` toolchain.

## Build and test

```sh
cargo build --locked
cargo nextest run -P unit --locked
cargo nextest run -P integration --locked
cargo nextest run -P functional --locked
cargo nextest run -P functional -E 'test(=walking_skeleton_get_roundtrip)' --locked
```

The last command runs the walking-skeleton end-to-end test only. It starts an in-process fake modem
on `127.0.0.1`, sends the real `reqwest` request, and asserts the reply bytes.

The nextest default profile selects **no** tests (`default-filter = "none()"`), so a bare
`cargo nextest run` exits 4 with `error: no tests to run`. Always pass `-P unit`, `-P integration` or
`-P functional`.

## Install

macOS (Apple Silicon) uses a Homebrew cask backed by the signed, notarized `.pkg`. The tap is
two-argument because the repository has no `homebrew-` prefix; Homebrew 7 also needs the tap trusted:

```sh
brew tap mbuckaway/sagemcom-cli-rs https://github.com/mbuckaway/sagemcom-cli-rs
brew trust mbuckaway/sagemcom-cli-rs
brew install --cask sagemcom
sagemcom --version
```

The auto-tapping form is `brew install --cask mbuckaway/sagemcom-cli-rs/sagemcom`. The package
installs both binaries, the service templates, the licence, this README and `daemon.toml.example`
into `/usr/local/bin` and `/usr/local/share`; it installs no service and never writes a password.

Linux (`amd64`, `arm64` or `armhf`) uses the apt repository:

```sh
curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/install.sh | bash
sagemcom --version
```

The script adds the signed apt source and installs `sagemcom`. To inspect it first:

```sh
curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/install.sh -o /tmp/install.sh
less /tmp/install.sh
bash /tmp/install.sh --dry-run       # prints the commands, changes nothing
bash /tmp/install.sh
```

A single downloaded `.deb` also works: `sudo apt-get install ./sagemcom_<version>_<arch>.deb`.

Updates are `brew upgrade --cask sagemcom` (macOS) and `sudo apt update && sudo apt upgrade sagemcom`
(Linux). There is no CLI self-updater. See [`docs/runbooks/updating.md`](docs/runbooks/updating.md).

From source:

```sh
cargo build --release --locked
```

Install the daemon as a user service after the package is installed. The package never starts it:

```sh
sagemcom-daemon init      # writes ~/.config/sagemcom/daemon.toml; refuses to overwrite without --force
sagemcom-daemon install   # renders the LaunchAgent or systemd user unit; prints the enable command
sagemcom-daemon authorize # macOS: launches the app bundle once to grant Local Network access
sagemcom-daemon start     # starts the installed service (launchctl / systemctl --user)
sagemcom-daemon uninstall # stops the service and removes the unit; leaves the config and logs
```

On macOS, `authorize` launches the app bundle and may raise a one-time Local Network prompt — click
Allow. If no prompt appears, enable **Sagemcom Daemon** under System Settings → Privacy & Security →
Local Network; the daemon cannot reach the modem without either. A source build has no app bundle, so
`authorize` reports that no bundle is installed and you skip it.

The daemon keeps its own rotating log at `~/Library/Logs/sagemcom-daemon.log` on macOS (current file
plus `.1`–`.4`, 10 MiB each); Linux uses journald. `--log-file`/`SAGEMCOM_LOG_FILE` select another
path. The password is not a config key. The daemon reads `SAGEMCOM_PASSWORD` (`SAGEMCOM_PW` is the
fallback) or `~/.config/sagemcom/.env` with mode `0600`. Never pass it on a command line.

## Platform support

- macOS on Apple Silicon (arm64) only; no Intel build. The cask requires macOS 14 (Sonoma) or newer;
  the `.pkg` itself still carries no `os-version min`.
- Linux `arm64`, `amd64` and `armhf` (Ubuntu 22.04 or newer, glibc 2.35 floor).
- No Windows.

## Usage

```sh
SAGEMCOM_PASSWORD='...' ./target/debug/sagemcom --host "$FAKE_MODEM_URL" --user admin get Device/DeviceInfo/SerialNumber
```

Set `FAKE_MODEM_URL` to the loopback URL of a running fake modem, for example
`http://127.0.0.1:18081`. The `walking_skeleton_get_roundtrip` test starts one and runs this same
command.

On success the command writes compact JSON plus one newline to stdout and exits 0. On failure it
writes a `{"error":{...}}` envelope to stderr and exits with a mapped code (for example, 3 for an
authentication failure and 5 for a transport failure).

The subcommands are the read and write leaves listed above, plus `sagemcom login`,
`sagemcom logout`, and the `sagemcom daemon` group (`status`, `config show`, `config set`,
`check-now`, `reboot`, `stop`), which drives a running `sagemcom-daemon` over its Unix socket
(`docs/DESIGN.md` §11). The global flags are `--host`, `--user`, `--password`, `--output`, `--config`,
`--env-file`, `--ca-cert`, `--insecure` and `--min-request-interval-ms <N>` (default 500 ms; `0`
disables the pacing applied to every modem API request). The `-o` selector accepts `json` (default),
`pretty`, `jsonl`, `tsv` and `raw`. Settings resolve from flags, then the environment, then `.env`, then
`cli.toml`, then the defaults (`192.168.1.1` and `admin`). `login` writes the session to the XDG
cache and `logout` clears it.

WARNING: `sagemcom get` opens a network connection to the host you give it. The default host
`192.168.1.1` is a real modem on that LAN. Point `--host` at a fake modem on loopback unless you
mean to touch the live device. Every write leaf accepts `--dry-run`, which prints the action and
sends nothing, and every destructive leaf (`delete`, `batch`, `rpc … reboot/reinitialize`,
`system reboot/factory-reset/password`, the delete leaves) exits 6 without `--yes`. No test writes
to a live modem or reboots one: the live-modem reboot test is deferred until every epic is complete
and the operator is onsite.

## The daemon

`sagemcom-daemon` owns the strict `daemon.toml` schema and validation, the secret loader and
`init`, the local-link/TCP/site probes, the pure ladder `decide`, the monitor loop with its policy
and reboot actuator (RE11), and the Unix-socket control plane (RE12). The `sagemcom daemon` group
drives it from the CLI (RE9). The loop logs in
once, runs one cycle per interval without overlap, re-logs in on a session error, and can reboot the
modem when its policy allows; no agent-run test reboots anything.

Two local-time schedules are available in `daemon.toml` and both are off by default. A periodic
timer (`daemon.scheduled_reboot_secs`) reboots every N seconds, and a weekly schedule
(`daemon.scheduled_reboot_weekday` plus `daemon.scheduled_reboot_time`, e.g. `"Sat"` and `"03:00"`)
reboots at the next occurrence of that local weekday and time after startup. The two are mutually
exclusive; the weekly keys are both-or-neither, the time is strict `HH:MM`, and the local time is
DST-aware. Either schedule consumes the same `max_reboots_per_run` cap as a failure reboot
(`docs/DESIGN.md` §10.3).

```sh
sagemcom-daemon init [--config PATH] [--force]    # write a commented daemon.toml template
sagemcom-daemon install                           # render the LaunchAgent or systemd user unit
sagemcom-daemon authorize                         # macOS: grant Local Network access via the app bundle
sagemcom-daemon start                             # start the installed service
sagemcom-daemon uninstall                         # stop it and remove the unit; keep config and logs
sagemcom-daemon [--config PATH] [--env-file PATH] [--log-file PATH] # run the monitor loop
```

`init` refuses to overwrite without `--force` and writes no secret. The monitor logs every cycle,
each reboot's reason and outcome, control actions, startup and shutdown; the rotating file is
`~/Library/Logs/sagemcom-daemon.log` on macOS and journald on Linux (`docs/DESIGN.md` §10.9).

With no subcommand the binary resolves the config path (`--config`, then
`$XDG_CONFIG_HOME/sagemcom/daemon.toml`, then `~/.config/sagemcom/daemon.toml`), loads and validates
it, then loads `SAGEMCOM_PASSWORD` or
`SAGEMCOM_PW` (or `--env-file`), logs in, and runs the loop until SIGTERM/SIGINT. Exit codes: 0 on a
clean shutdown, 2 for an invalid config or an unresolvable path, 3 for a missing password or an auth
failure, 5 for a network or protocol failure. It refuses to start with `AGENT=1` unless
`SAGEMCOM_ALLOW_AGENT=1` is set, because the daemon can reboot the modem. The password is never
printed or logged.

## Quality gate

One command runs the whole local gate, mirroring the CI jobs:

```sh
bash scripts/validate-rust.sh
```

It runs `gitleaks` over all history, `cargo fmt`, clippy with `-D warnings`, rustdoc with
`-D warnings`, the doctests, the `unit` and `functional` nextest profiles (with a non-zero count
assert), merged unit+functional branch coverage with the `>= 90` lines/branches and
`branches.count > 0` floor, `cargo deny`, `cargo audit` (no `--locked` in 0.23), `cargo machete`,
the MSRV check, `scripts/fixtures-verify.sh`, `scripts/parity-tests-verify.sh --check`, and the
fail-closed no-skipped-test check over `crates/`. Each step prints `ok:` or `FAIL:`, and the script
exits 1 if any failed. If the local advisory database is stale or malformed, run
`cargo audit --db <path> --no-fetch` against an existing clone, or remove `~/.cargo/advisory-db` and
let the next run refetch it.

## Release

Per tag `v<version>` the release workflow builds, signs and notarizes a macOS `.pkg`, wraps it in a
signed, notarized `.dmg`, builds `arm64`, `amd64` and `armhf` Ubuntu `.deb` packages (armhf is
cross-compiled), and publishes `SHA256SUMS` plus `SHA256SUMS.minisig`. The tag also opens a PR that
bumps the Homebrew cask, and publishing the release rebuilds the signed apt repository on GitHub
Pages (`https://mbuckaway.github.io/sagemcom-cli-rs/`). There is no tarball and no CLI self-updater.
Verify a downloaded artifact against `SHA256SUMS` with `sha256sum -c` (Linux) or `shasum -a 256 -c`
(macOS); the checksum signature is published as `SHA256SUMS.minisig`. No release has been published
yet; the operator procedure is [`docs/runbooks/release.md`](docs/runbooks/release.md), and the
archive layout is [`docs/runbooks/apt-repo.md`](docs/runbooks/apt-repo.md).

## Licence

MIT — see [`LICENSE`](LICENSE).
