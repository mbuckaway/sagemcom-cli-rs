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
> `upnp show`, `diag arp/speedtest-results`, `system logs/accounts`), `login`/`logout`, six output
> formats (`human` default, `json`, `pretty`, `jsonl`, `tsv`,
> `raw`), the one `config.toml` and the XDG session cache. RE8 added the write surface: the
> root writes (`set`, `add`, `delete`, `rpc`, `batch`), the group writes
> (`host rename/set-type/forget`, `wifi set/radio-set/wps/scan`, `dhcp reserve/unreserve/set`,
> `portfw add/rm/enable/disable`, `dmz set/off`, `firewall level/ping`, `ddns set`, `upnp on/off`,
> `diag ping/traceroute/nslookup/arping/dhcp-servers/speedtest`, `leds on/off`,
> `system reboot/factory-reset/password`), every destructive command behind `--yes` and
> `--dry-run`. v1.4.0 adds default human-readable output with config-backed colors and `--color`,
> plus `wifi steering show/set`, `wifi mac-filter show/set`, `wifi radio-advanced`, the
> `wifi set --wmm/--uapsd/--direct-multicast` options, the new `wifi radio-set` flags,
> `host block --hours`, `host unblock`, `host hide/unhide`, `firewall set`, `time set`, `dns set`
> and the forwardings read in `dns`. The daemon covers the one `config.toml` and its startup gate, the
> local-link/TCP/site probes, the pure ladder `decide`, the monitor loop and the reboot actuator
> (RE10–RE11); RE12 added the Unix-socket control plane and RE9 the CLI daemon group. RE13 adds the
> user-service packaging. The live-modem reboot test is deferred until every epic is complete and the
> operator is onsite.

**Configuration model.** One `config.toml` now holds every setting for both binaries;
`cli.toml`, `daemon.toml` and `.env` are gone, and no environment variable sets a setting. This
reverses the earlier two-file decision (ADR-008): the CLI and the daemon read the same schema, and a
`config set` that a running daemon cannot apply live reports the fields that need a restart instead
of risking a split configuration.

## Layout

- `crates/sagemcom-api` — the async API library (internal workspace crate, not published).
- `crates/sagemcom-config` — the one `config.toml` schema, loader, validator, atomic saver,
  migrator, platform paths and the Local Network grant record that both binaries share.
- `crates/sagemcom-cli` — the `sagemcom` CLI.
- `crates/sagemcom-daemon` — the connectivity monitor + local control plane (`sagemcom-daemon`).
- `image-builder/` — a Python tool that turns a released armhf `.deb` into a flash-ready Orange Pi
  Zero image (see [Image builder](#image-builder)); it is not part of the Rust workspace.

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
installs both binaries, the service templates, the licence, this README and `config.toml.example`
into `/usr/local/bin` and `/usr/local/share`; it installs no service and creates no per-user file.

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

Create the one configuration file and install the daemon as a user service after the package is
installed. The package never starts the daemon. The package's installer scripts run as root, and
root is exempt from Local Network privacy, so neither the package nor its scripts can create the
per-user file or grant the permission; run these commands as the account that will use the daemon:

```sh
sagemcom config init                        # writes ~/.config/sagemcom/config.toml at mode 0600
sagemcom config set modem.host <host>
sagemcom config set modem.user <user>
sagemcom config set modem.password --stdin  # reads the value from standard input
sagemcom-daemon install                     # renders the LaunchAgent or systemd user unit
sagemcom-daemon authorize                   # macOS: launches the app bundle once for Local Network access
sagemcom-daemon start                       # starts the installed service
sagemcom-daemon uninstall                   # stops it and removes the unit; keeps config and logs
```

`modem.host`, `modem.user` and `modem.password` have no defaults, so the daemon and every command
that reaches the modem exit 8 until all three are set. On macOS, `authorize` launches the app bundle
and may raise a one-time Local Network prompt — click Allow. If no prompt appears, enable **Sagemcom
Daemon** under System Settings → Privacy & Security → Local Network; the daemon cannot reach the
modem without either. `authorize` writes a `local-network-grant` record beside the socket naming the
bundle that ran it; the daemon checks that record at startup, but the record proves the step ran on
this machine, not that the permission is currently active. A source build has no app bundle, so
`authorize` reports that no bundle is installed and you skip it.

The daemon keeps its own rotating log at `~/Library/Logs/sagemcom-daemon.log` on macOS (current file
plus `.1`–`.4`, 10 MiB each); Linux uses journald. `sagemcom config set logging.file <path>` selects
another path, and `logging.max_bytes`/`logging.max_files` set the rotation. The password is
`modem.password`, stored only in the `0600` file; `config set modem.password --stdin` keeps it out of
the process list and the shell history. Never pass it on a command line.

## Platform support

- macOS on Apple Silicon (arm64) only; no Intel build. The cask requires macOS 14 (Sonoma) or newer;
  the `.pkg` itself still carries no `os-version min`.
- Linux `arm64`, `amd64` and `armhf` (Ubuntu 22.04 or newer, glibc 2.35 floor).
- No Windows.

## Usage

```sh
./target/debug/sagemcom --host http://192.0.2.10 get Device/DeviceInfo/SerialNumber
./target/debug/sagemcom --host http://192.0.2.10 -o json get Device/DeviceInfo/SerialNumber
```

The command takes the user and password from `config.toml` and the host from the flag for this run.
Replace `192.0.2.10` with the modem's address, or point `--host` at a fake modem. The
`walking_skeleton_get_roundtrip` test starts an in-process fake modem on loopback, writes a
temporary `config.toml`, and runs this same command against it.

On success the command writes human-readable text to stdout plus one newline and exits 0. On failure
it writes a human error (`error: <message>`, with indented extras) to stderr by default; every
machine format keeps the `{"error":{...}}` envelope. It exits with a mapped code (for example, 3 for
an authentication failure, 5 for a transport failure and 8 for a configuration failure).

The subcommands are the read and write leaves listed above, plus `sagemcom login`,
`sagemcom logout`, the `sagemcom config` group (`init`, `path`, `list`, `get`, `set`, `migrate`,
`doctor`), and the `sagemcom daemon` group (`status`, `config show`, `check-now`, `reload`, `reboot`,
`stop`), which drives a running `sagemcom-daemon` over its Unix socket (`docs/DESIGN.md` §11).
The v1.4.0 control surface adds:

- `wifi steering show` and `wifi steering set` (`--enable`/`--disable`, `--bsd-scheme`,
  `--bss-transition`, `--legacy-band-steering`, `--bounce-window`, `--bounce-counts`,
  `--bounce-dwell`, `--phy-rate`, `--slowest-link-airtime`, `--debug`);
- `wifi mac-filter show AP` and `wifi mac-filter set AP` (`--mode`, `--add`, `--remove`, `--clear`);
- `wifi radio-advanced RADIO`, the new `wifi radio-set` flags (auto-channel refresh, extension
  channel, guard interval, beacon/DTIM periods, frag/RTS thresholds, retry limits, preamble, packet
  aggregation and MCS), and `wifi set --wmm/--uapsd/--direct-multicast on|off`;
- `host block IDENT --hours N`, `host unblock`, `host hide` and `host unhide`;
- `firewall set --port-scan-detection/--block-fragmented on|off`;
- `time set --enable/--disable`, `--server N HOST`, `--timezone`, `--sync-interval`;
- `dns set` (`--relay-enable`/`--relay-disable`, `--client-enable`/`--client-disable`,
  `--cache-size`, `--forward-uid`, `--forward-server`, `--forward-enable`/`--forward-disable`,
  `--forward-remove UID`), and the `dns` read now includes the relay forwardings table.
  `--forward-remove` sends `deleteChild`, so it needs `--yes` unless `--dry-run`.

The settings come from `config.toml`. The file is
`$XDG_CONFIG_HOME/sagemcom/config.toml` when that variable is set and not empty, else
`~/.config/sagemcom/config.toml`; `--config` selects another path. `--host`, `--user` and
`--password` override `[modem]` for one run and never write the file, and the file must still exist
and validate. `-o/--output` is a per-command presentation choice (`human` is the default; `json`,
`pretty`, `jsonl`, `tsv` and `raw` are the others), and `output.format` sets the default when no
flag is given. `--color <auto|always|never>` overrides `[output] color` for one run. No environment
variable sets a setting, and there is no default host, user or password. The former `--timeout`,
`--min-request-interval-ms`, `--socket`, `--ca-cert`, `--insecure`, `--env-file` and `--log-file`
flags are gone; those settings now live under `[connection]`, `[control]` and `[logging]`. `login`
writes the session to the XDG cache and `logout` clears it.

## Output and color

`sagemcom` has six output formats: `human` (the default), `json`, `pretty`, `jsonl`, `tsv` and
`raw`. Select one per run with `-o/--output <FORMAT>` or set the default with
`sagemcom config set output.format <FORMAT>`; `config init` writes `format = "human"`. An existing
`config.toml` that still says `format = "json"` keeps JSON output until you run
`sagemcom config set output.format human`.

The human renderer mirrors the JSON shape: scalars render inline, objects align `key: value` rows,
arrays of objects render aligned tables with a header row, arrays of scalars join with commas, and
empty objects/arrays render the muted `(none)` placeholder. Command families have bespoke layouts
(for example `status`, `info`, `hosts`, `wan`, `fiber`, `lan`, `dns`, `time`, `voice`, `usb`,
`leds`, the Wi-Fi/DHCP/NAT/firewall/DDNS/UPnP/diagnostics views, `describe`/`tree`/`commands`/`get`,
daemon and configuration views, write confirmations and dry-run previews). Layout widths are computed
on plain text, so color never changes alignment and color off emits no escape bytes. `batch` keeps
compact JSON as its default output when `output.format = "human"` and no `-o` flag is given; pass
`-o human` to get the human layout.

`[output] color` selects `auto` (the default), `always` or `never`. `auto` writes color only when
the stream is a terminal, checked separately for stdout and stderr; the global `--color
<auto|always|never>` flag overrides the config value for one run and never writes the file. No
environment variable sets the format or color mode.

The twelve `[output.colors]` roles accept the ANSI names `default`, `black`, `red`, `green`,
`yellow`, `blue`, `magenta`, `cyan`, `white`, the bright variants `brightred`, `brightgreen`,
`brightyellow`, `brightblue`, `brightmagenta`, `brightcyan`, `brightwhite`, and `grey` (ANSI 90;
`brightblack` is an alias for it). The defaults live in `sagemcom-config`, and a missing `color` or
missing/partial `[output.colors]` key falls back to them when an older file is loaded:

| Role | Default | Used for |
| --- | --- | --- |
| `heading` | `brightcyan` | Section titles and table headers |
| `key` | `brightblue` | Object keys and field labels |
| `string` | `default` | String values |
| `number` | `brightyellow` | Numeric values |
| `boolean_true` | `brightgreen` | True values and on/active indicators |
| `boolean_false` | `brightred` | False values and off/inactive indicators |
| `null` | `grey` | Null and absent values |
| `info` | `brightcyan` | Informational status lines |
| `ok` | `brightgreen` | Success results, ok checks and write confirmations |
| `warn` | `brightyellow` | Warning lines on stderr |
| `error` | `brightred` | Error lines on stderr and failed states |
| `muted` | `grey` | Secondary text, `(none)` markers and hints |

Warnings go to stderr (never stdout) and use the `warn` color when color is on. In human mode
errors go to stderr as `error: <message>` in the `error` color with indented extras; every machine
format (`json`, `pretty`, `jsonl`, `tsv`, `raw`) keeps the `{"error":{...}}` envelope on stderr,
which is uncolored.

WARNING: `sagemcom get` opens a network connection to the configured host. That host is your real
modem unless you point `--host` at a fake one. Do not run a command against the live device unless
you mean to touch it. Every write leaf accepts `--dry-run`, which prints the action and
sends nothing, and every destructive leaf (`delete`, `batch`, `rpc … reboot/reinitialize`,
`system reboot/factory-reset/password`, the delete leaves) exits 6 without `--yes`. No test writes
to a live modem or reboots one: the live-modem reboot test is deferred until every epic is complete
and the operator is onsite.

## The daemon

`sagemcom-daemon` reads the same `config.toml` as the CLI and never writes it. The schema, the strict
loader and validator, the atomic save, the migrator, the platform paths and the Local Network grant
record live in `sagemcom-config` and are shared with the CLI. The daemon runs the local-link/TCP/site
probes, the pure ladder `decide`, the monitor loop with its policy and reboot actuator (RE11), and
the Unix-socket control plane (RE12). The `sagemcom daemon` group drives it from the CLI (RE9). The
loop logs in once, runs one cycle per interval without overlap, re-logs in on a session error, and
can reboot the modem when its policy allows; no agent-run test reboots anything.

The startup gate runs before the login. The configuration must load, parse and validate: a missing
file, a file that grants group or other access, an unknown key, a newer `schema_version`, or an
empty `modem.host`/`modem.user`/`modem.password` all exit 8 with the fix named. On macOS with
`daemon.require_local_network_grant = true`, a `local-network-grant` record must exist beside the
control socket and name the running bundle (`v1 <epoch> <bundle-id> <bundle-path>`); it proves that
`authorize` ran on this machine, not that the permission is currently active. Linux skips the grant
check. A LAN probe that fails only logs a warning and the daemon continues, because a denied
permission and a powered-off modem look the same at the socket layer. The daemon refuses to start
with `AGENT=1` unless `SAGEMCOM_ALLOW_AGENT=1` is set, because it can reboot the modem.

Two local-time schedules are available in `[daemon]` and both are off by default. A periodic timer
(`daemon.scheduled_reboot_secs`) reboots every N seconds, and a weekly schedule
(`daemon.scheduled_reboot_weekday` plus `daemon.scheduled_reboot_time`, e.g. `"Sat"` and `"03:00"`)
reboots at the next occurrence of that local weekday and time after startup;
`daemon.schedule_timezone` selects `system` (the default) or a time zone that jiff knows. The two
are mutually exclusive; the weekly keys are both-or-neither, the time is strict `HH:MM`, and the
local time is DST-aware. Either schedule consumes the same `max_reboots_per_run` cap as a failure
reboot (`docs/DESIGN.md` §10.3).

```sh
sagemcom config init [--config PATH] [--force]    # write the commented config.toml template
sagemcom config set <key> <value>                 # the only durable way a setting changes
sagemcom-daemon install                           # render the LaunchAgent or systemd user unit
sagemcom-daemon authorize                         # macOS: grant Local Network access via the app bundle
sagemcom-daemon start                             # start the installed service
sagemcom-daemon uninstall                         # stop it and remove the unit; keep config and logs
sagemcom-daemon [--config PATH]                   # run the monitor loop
```

`config init` refuses to overwrite without `--force` and writes the three required keys empty.
`config set` writes the file atomically at mode `0600`, then asks a running daemon to reload and
reports the fields that need a restart (`modem.*`, `connection.*`, `control.socket_path` and
`logging.*`; every other change applies live). The monitor logs every cycle, each reboot's reason
and outcome, control actions, startup and shutdown; the rotating file is
`~/Library/Logs/sagemcom-daemon.log` on macOS and journald on Linux (`docs/DESIGN.md` §10.9).

With no subcommand the binary resolves the config path (`--config`, then
`$XDG_CONFIG_HOME/sagemcom/config.toml`, then `~/.config/sagemcom/config.toml`), loads and validates
it, runs the startup gate, logs in, and runs the loop until SIGTERM/SIGINT. Exit codes: 0 on a
clean shutdown, 2 for invalid usage or a control-socket bind conflict, 3 for a rejected credential,
5 for a network failure, and 8 for a configuration that cannot be loaded or that fails the startup
gate. The password is never printed or logged, and the daemon never writes the file.

## Image builder

`image-builder/` is a separate Python package (`orangepi-image-builder`, console script
`build_image`) that produces a flash-ready Armbian image for the **Orange Pi Zero** — the 32-bit
armv7 board this project uses as a small always-on box. It is not part of the Cargo workspace.

It downloads a base Armbian image (Ubuntu 26.04 `resolute` minimal by default), the `armhf` `.deb`
from this repository's releases, and the AdGuard Home armv7 binary, then mounts the image, injects
the payload, and unmounts it:

- the deb under `/root/payload/`, for first boot to install;
- AdGuard Home under `/opt/AdGuardHome` with its own configuration and systemd unit;
- hostname, `/etc/hosts`, Avahi and a netplan configuration (static by default, or DHCP);
- `orangepi-provision.service`, a first-boot unit that installs the deb, creates the `sagemcom`
  service account, writes its daemon configuration, enables the daemon unit and linger, starts
  AdGuard Home and ssh, and then disables itself.

```sh
pip install -e image-builder        # Python 3.15
build_image                         # default board, current release
build_image --image /path/to/base.img --keep-work --dry-run
build_image --config build.toml --hostname edge
```

It runs natively on Linux (`losetup`, `partprobe`, `mount`, so root or `sudo`) and on macOS through
a Lima VM, because the host cannot mount ext4; the backend is detected automatically. The builder
needs `curl`, `xz` and `tar`. `image-builder/README.md` covers the VM setup and every flag.

The built-in defaults target one specific LAN — `192.168.2.9/24`, gateway and DNS `192.168.2.1`,
login `mark`, hostname `adguard`, modem `192.168.2.1`. Pass `--ip`, `--gateway`, `--dns`, `--user`,
`--hostname`, `--modem-host` and `--sagemcom-version` explicitly for any other network.

> **The image builder was not part of the 1.3.0 configuration change.** Its provisioning script
> still writes `daemon.toml` and `.env` and starts the daemon with `--env-file`, which 1.3.0 removed,
> so a board built from a 1.3.0 or later `.deb` starts with no `config.toml` and the daemon exits 8.
> Run `sagemcom config migrate` and `sagemcom config set modem.password --stdin` on first boot, or
> update `image-builder/config/provisioning.sh` to write `config.toml` directly, before relying on a
> fresh image.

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
