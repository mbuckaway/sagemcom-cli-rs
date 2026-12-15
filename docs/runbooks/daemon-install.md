# Runbook — install and remove the `sagemcom-daemon` service

**Status:** implemented (RE13). `init`, `install`, `authorize`, `start` and `uninstall` exist, the
monitor loop is implemented (RE11), and the templates ship under `packaging/`. The operator
acceptance on macOS ARM and Linux is still pending; see §10, which carries the blocker.

**Decides:** the platform payload paths, file modes, service definitions, the template data
directory, and the enable/disable commands for `sagemcom-daemon` on macOS ARM and on Linux ARM/x86.

**Applies to:** the operator who installs the monitor on the machine that stays on the network with
the modem.

**Companions:** `docs/CI-AND-RELEASE.md` §7 (packaging), `docs/ARCHITECTURE.md` §8 (deployment),
`docs/DESIGN.md` §10.8 (service subcommands), `docs/runbooks/release.md`.

---

## The rules, up front

1. **User-level only by default.** A LaunchAgent on macOS, a `systemd --user` unit on Linux. No root,
   no `sudo` for the daemon, no system-wide unit, no LaunchDaemon.
2. **The package installs binaries and templates. It does not install or start a service for a user.**
   `sagemcom-daemon install` renders the template into the invoking user's home and prints the enable
   command; the operator runs it.
3. **The password lives in the 0600 `config.toml`, never in a plist, a unit, or a command line.**
   The file is the only source of a setting; `cli.toml`, `daemon.toml` and `.env` no longer exist,
   and no environment variable sets a setting. `sagemcom config set modem.password --stdin` is the
   documented write path.
4. **The daemon may reboot the modem; the operator installs and starts it.** An agent may inspect the
   config but never starts a rebooting ladder. With its default config the daemon reboots a modem
   that is **off** after 5 consecutive failed minutes, subject to a cap of 12 reboots **per daemon
   lifetime**; a modem whose TCP port answers but whose API hangs is quarantined instead (no reboot,
   six hours by default). The rolling 24 h window is in-memory and is cleared when the daemon
   restarts (`DESIGN.md` §10.3). Read §5 before enabling it.
5. **No agent may issue a live reboot.** Triggering `POST /v1/reboot`, `sagemcom system reboot`, or
   `client.reboot()` is operator-only (`AGENTS.md`). The daemon's automatic reboot is the product
   working as configured, not an agent action. The binary refuses to start when `AGENT=1`, so the
   service environment must never set it; `SAGEMCOM_ALLOW_AGENT=1` is the deliberate operator
   override.
6. **A user-level service stops at logout.** That is the accepted default. 24/7 coverage is an
   explicit opt-in (`loginctl enable-linger` on Linux; a root LaunchDaemon or system unit on macOS,
   documented as an alternative, not provided by the package).

---

## 1. What gets installed where

| Item | macOS | Linux |
|---|---|---|
| CLI binary | `/usr/local/bin/sagemcom` | `/usr/bin/sagemcom` |
| Daemon binary | `/usr/local/bin/sagemcom-daemon` | `/usr/bin/sagemcom-daemon` |
| Daemon app bundle (the service executable) | `/usr/local/libexec/sagemcom/sagemcom-daemon.app` | — |
| LaunchAgent template | `/usr/local/share/sagemcom/packaging/ca.buckaway.sagemcom-daemon.plist.in` | — |
| systemd template | — | `/usr/share/sagemcom/packaging/sagemcom-daemon.service.in` |
| Config (holds the secret) | `~/.config/sagemcom/config.toml` (0600) | `~/.config/sagemcom/config.toml` (0600) |
| Control socket | `~/Library/Application Support/sagemcom/daemon.sock` (0600) | `$XDG_RUNTIME_DIR/sagemcom-daemon.sock` (0600), else `~/.local/state/sagemcom/daemon.sock` (parent 0700) |
| Local Network grant record (parent of `control.socket_path`) | `~/Library/Application Support/sagemcom/local-network-grant` (0600) by default | — |
| Service file | `~/Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist` | `~/.config/systemd/user/sagemcom-daemon.service` |
| Logs | `~/Library/Logs/sagemcom-daemon.log` (0600, rotating: `.log` + `.1`–`.4`, 10 MiB each) and `.err.log` for launchd stderr | journald (`journalctl --user -u sagemcom-daemon`); no file by default |

The config is 0600 because it holds the password; a file that grants group or other access is
refused. The socket is 0600 and is same-user only; there is no token because there is no new trust
boundary (`ARCHITECTURE.md` ADR/§8.3).

---

## 2. Install — macOS (Apple Silicon)

### 2.1 Install the binaries

Through the Homebrew cask (the supported update path):

```sh
brew tap mbuckaway/sagemcom-cli-rs https://github.com/mbuckaway/sagemcom-cli-rs
brew trust mbuckaway/sagemcom-cli-rs
brew install --cask sagemcom
sagemcom --version
sagemcom-daemon --version
```

From the release `.pkg` directly:

```sh
V=0.1.0
curl -fsSL "https://github.com/mbuckaway/sagemcom-cli-rs/releases/download/v${V}/sagemcom-${V}.pkg" \
  -o /tmp/sagemcom.pkg
pkgutil --check-signature /tmp/sagemcom.pkg
spctl --assess --type install /tmp/sagemcom.pkg
sudo installer -pkg /tmp/sagemcom.pkg -target /
sagemcom --version
sagemcom-daemon --version
```

From a local build (no package needed; use this for the operator acceptance before a release is
published):

```sh
cargo build --release
export SAGEMCOM_DATA_DIR="$PWD/packaging"     # the two *.in templates
./target/release/sagemcom-daemon --version
./target/release/sagemcom-daemon install
```

`install` resolves the template from `SAGEMCOM_DATA_DIR` first, then from
`<dir(binary)>/../share/sagemcom/packaging/`, then from `$XDG_DATA_DIRS`. A release package installs
the templates under `share/sagemcom/packaging/`, so the override is only needed for a local build.

A source build has no app bundle: `sagemcom-daemon authorize` reports that no bundle is installed,
and the launchd job has no bundle identity, so macOS denies it Local Network access. With the default
`daemon.require_local_network_grant = true` the daemon also refuses to start with no bundle (exit 8),
because it cannot prove that `authorize` ran. For a local build, either install the package or set
`daemon.require_local_network_grant = false` and run in the foreground from a terminal that already
holds the grant (see §2.7). The same applies to the operator acceptance run before a release is
published.

### 2.2 Create the config

```sh
sagemcom config init
sagemcom config set modem.host <host>
sagemcom config set modem.user <user>
sagemcom config set modem.password --stdin   # reads the password, never argv
```

`config init` writes the full commented template at 0600. The three required keys ship empty; the
daemon and the CLI exit 8 until they are set. Run `sagemcom config doctor` after `install` and
`authorize`/`start`: before the service file and socket exist it reports those as failures. The file
is strict: an unknown key or section is rejected at startup, so a typo fails loudly instead of being
ignored. Defaults are the operating values until you change them:

| Key | Default |
|---|---|
| `modem.port` | `80` |
| `modem.protocol` | `"auto"` |
| `connection.timeout_secs` | `30.0` |
| `connection.min_request_interval_ms` | `500` |
| `connection.verify_tls` | `true` |
| `output.format` | `"human"` |
| `output.color` | `"auto"` |
| `output.colors.heading` | `"brightcyan"` |
| `output.colors.key` | `"brightblue"` |
| `output.colors.string` | `"default"` |
| `output.colors.number` | `"brightyellow"` |
| `output.colors.boolean_true` | `"brightgreen"` |
| `output.colors.boolean_false` | `"brightred"` |
| `output.colors.null` | `"grey"` |
| `output.colors.info` | `"brightcyan"` |
| `output.colors.ok` | `"brightgreen"` |
| `output.colors.warn` | `"brightyellow"` |
| `output.colors.error` | `"brightred"` |
| `output.colors.muted` | `"grey"` |
| `daemon.interval_secs` | `60` |
| `daemon.probe_timeout_secs` | `5` |
| `daemon.failure_threshold` | `5` |
| `daemon.reboot_cooldown_secs` | `1800` |
| `daemon.stuck_modem_cooldown_secs` | `21600` |
| `daemon.max_reboots_per_run` | `12` |
| `daemon.scheduled_reboot_secs` | `0` |
| `daemon.scheduled_reboot_weekday` | `""` (off) |
| `daemon.scheduled_reboot_time` | `""` (off) |
| `daemon.schedule_timezone` | `"system"` |
| `daemon.interface` | `"auto"` |
| `daemon.require_local_network_grant` | `true` |
| `probes.sites` | Google 204, Cloudflare trace, example.com |
| `control.socket_path` | `""` (platform default) |
| `logging.file` | `""` (platform default) |
| `logging.filter` | `"info"` |
| `logging.max_bytes` | `10485760` |
| `logging.max_files` | `5` |

`output.format` accepts `human`, `json`, `pretty`, `jsonl`, `tsv` or `raw` (default `human`);
`output.color` accepts `auto`, `always` or `never` (default `auto`); the twelve `output.colors`
roles take an ANSI color name or `default` (no color). `--output` and `--color` override both for
one run and never write the file.

**Migration:** `sagemcom config migrate` reads the old `cli.toml` and `daemon.toml` (from the config
directory or `--from <dir>`), carries the keys the one schema still has, reports every dropped key,
and writes `config.toml`; `--import-env-file <path>` reads `SAGEMCOM_PASSWORD` or a related name from
an old `.env` for `modem.password`. The former `daemon.max_reboots_per_day` key is now
`daemon.max_reboots_per_run`. The old files are left untouched and are not read at runtime.

### 2.3 Write the secret

The password is the `modem.password` field in the 0600 config file. Set it from standard input so it
never appears in the process list or shell history:

```sh
sagemcom config set modem.password --stdin
```

The daemon wraps the value in `SecretString` and exposes it only at the login call site
(`DESIGN.md` §10.1). `config get modem.password` and `daemon config show` print `***`; use
`--show-secrets` only in a private terminal.

### 2.4 Validate before installing the service

Start the daemon **in the foreground** for one cycle and stop it with Ctrl-C. Startup loads and
validates the config, then checks the Local Network record on macOS, then logs in before the first
cycle, so a bad field or a bad password fails here instead of inside a `KeepAlive` loop:

```sh
RUST_LOG=info sagemcom-daemon --config ~/.config/sagemcom/config.toml
# the startup line appears after login; the first cycle result follows within the interval
```

Exit codes: `8` for a configuration that cannot be loaded or validated (the message names the key and
the `config set` fix), for an empty required key, for a loose file mode, for a newer
`schema_version`, and for a macOS grant refusal; `3` for a rejected login; `5` only when the HTTP
client cannot be built (a network or protocol failure at login leaves the daemon running without a
session, and each cycle retries); `0` after Ctrl-C. A startup LAN probe that fails only logs a
warning: a powered-off modem, an unreachable host and a missing Local Network permission look the
same at the socket layer. The daemon logs out with a 2 s cap and exits within 8 s. Do not leave it
running while you edit the service file, and do not run it on a machine where you do not want the
ladder to observe and (after the threshold) reboot or quarantine.

### 2.5 Render, start and verify the LaunchAgent

```sh
sagemcom-daemon install
# prints, but does not run:
#   run `sagemcom-daemon authorize` to grant Local Network access
#   launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist
sagemcom-daemon authorize       # answer Allow once; see §2.7
sagemcom-daemon start
launchctl print "gui/$(id -u)/ca.buckaway.sagemcom-daemon" | head -30
```

`authorize` launches the installed app bundle once through `open -W`, which raises the Local Network
prompt, and succeeds only when the grant marker is fresh. It is a one-time step per user; a Linux
install has no such permission and no `authorize` step.

`sagemcom-daemon start` asks `launchctl print` whether the label is already loaded: it runs
`launchctl bootstrap` for a stopped label and `launchctl kickstart -k` for a running one. It refuses
when the plist is absent (exit 2) and tells you to run `install`. The printed `bootstrap` line is the
manual equivalent if you prefer to run it yourself.

The plist sets `RunAtLoad`, `KeepAlive`, `Umask 077` (stored as the decimal integer `63`), and
absolute `ProgramArguments` with `--config`. It carries no environment block and no password. Never add
`AGENT=1` to the service environment: the daemon refuses to start with it. `SAGEMCOM_ALLOW_AGENT=1` is
the deliberate override.

The daemon writes its own rotating `~/Library/Logs/sagemcom-daemon.log` (0600; the current file plus
`.1`–`.4`, 10 MiB each, `DESIGN.md` §10.9). `StandardErrorPath` in the plist still captures launchd
stderr at `~/Library/Logs/sagemcom-daemon.err.log`; the plist sets no `StandardOutPath`.

### 2.6 Verify

```sh
sagemcom daemon status
sagemcom daemon config show
tail -n 50 ~/Library/Logs/sagemcom-daemon.log
tail -n 50 ~/Library/Logs/sagemcom-daemon.err.log
```

`daemon status` talks to the 0600 Unix socket. If it reports "daemon socket not found", the service
did not start — read both logs before touching the plist. The log path is `logging.file` and the
filter is `logging.filter` in `config.toml`; there is no `--log-file` flag and no environment
variable.

### 2.7 Local Network access on macOS

macOS records the Local Network privacy decision against a bundle identifier, so the service runs
from the signed app bundle `/usr/local/libexec/sagemcom/sagemcom-daemon.app`, not the bare LaunchAgent
binary. The package installs the bundle and `sagemcom-daemon install` points the plist at its
executable.

**Symptom.** Every cycle logs `the modem does not answer` (and the startup login fails with
`connection failed`), while `ping`, `curl` and `nc` reach the modem from a shell.

**Cause.** The daemon has no Local Network grant, so macOS silently drops every connection to the
modem's subnet. The system log shows `nehelper`/`UserEventAgent` cannot find a bundle ID for the job.

**Fix.** Run the command, then answer the prompt:

```sh
sagemcom-daemon authorize
```

Click **Allow** when macOS asks for Local Network access. If no prompt appears — a background app can
be denied without one — open **System Settings → Privacy & Security → Local Network** and enable
**Sagemcom Daemon**.

**Verify.** The next cycle logs `ok=true`, and `sagemcom daemon status` reports
`consecutive_failures` 0:

```sh
grep 'ok=true' ~/Library/Logs/sagemcom-daemon.log | tail -n 1
sagemcom daemon status
```

`authorize` succeeds only when the record is fresh (written within the last 120 s). The record is
`local-network-grant` (0600) in the parent directory of `control.socket_path` — by default
`~/Library/Application Support/sagemcom/local-network-grant`, but a custom socket path moves it. The
record is `v1 <epoch> <bundle-id> <bundle-path>` and names the bundle that earned it. **The daemon
reads it at startup**: with `daemon.require_local_network_grant = true` (the default) an absent,
malformed, foreign or moved record exits 8, because the record is the proof that `authorize` ran on
this machine. It cannot prove that the permission is currently active — Apple exposes no API for
that — so a record can exist while macOS still drops the connection; the startup LAN probe then logs
a warning and the daemon continues. Deleting the record makes the next startup refuse until
`authorize` runs again; it does not erase the macOS decision, so if the prompt does not return, toggle
**Sagemcom Daemon** off and on in the Settings list:

```sh
rm ~/Library/Application\ Support/sagemcom/local-network-grant
```

The package cannot create the per-user file or grant the permission: installer scripts run as root,
and root is exempt from Local Network privacy. The sequence is always `sagemcom config init` →
`config set modem.host|user|password` → `sagemcom-daemon install` → `authorize` → `start`.

**CLI caveat.** The same permission gates any local-subnet client. An interactive `sagemcom` inherits
the grant of the terminal it runs in, so it works from your shell. A `cron` job or a bare,
non-bundled `launchd` agent gets no grant and hits the same silent block — the daemon's own
LaunchAgent avoids this by running the app-bundle executable. Schedule automation through the daemon,
not through CLI calls.

---

## 3. Install — Linux (ARM or x86)

### 3.1 Install the package

From the apt repository (the supported update path):

```sh
curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/install.sh | bash
sagemcom --version
sagemcom-daemon --version
```

`install.sh` adds `/usr/share/keyrings/sagemcom-archive-keyring.gpg` and the deb822 source, then runs
`apt-get install -y sagemcom`. The archive indexes `amd64`, `arm64` and `armhf`. To inspect first,
download it and run `bash /tmp/install.sh --dry-run` (`docs/runbooks/updating.md`).

A single `.deb` also installs directly:

```sh
V=0.1.0
ARCH=$(dpkg --print-architecture)          # arm64, amd64 or armhf
curl -fsSL "https://github.com/mbuckaway/sagemcom-cli-rs/releases/download/v${V}/sagemcom_${V}_${ARCH}.deb" \
  -o /tmp/sagemcom.deb
sudo apt-get install -y /tmp/sagemcom.deb
sagemcom --version
sagemcom-daemon --version
```

`Depends: libc6 (>= 2.35), libgcc-s1 (>= 3.0), ca-certificates`. The binary is built on the glibc 2.35
floor; installing on an older distro fails at dependency resolution, which is the intended loud
failure.

### 3.2 Config and secret

```sh
sagemcom config init
sagemcom config set modem.host <host>
sagemcom config set modem.user <user>
sagemcom config set modem.password --stdin
```

Run `sagemcom config doctor` after `install` and `start`; before the unit and socket exist it reports
those as failures.

### 3.3 Render, start and verify the user unit

```sh
sagemcom-daemon install
sagemcom-daemon start
systemctl --user status sagemcom-daemon
journalctl --user -u sagemcom-daemon -n 50 --no-pager
```

Linux has no Local Network permission, so there is no `authorize` step here; the command prints that
no grant is needed.

`sagemcom-daemon start` runs `systemctl --user daemon-reload` then `systemctl --user start
sagemcom-daemon`. It refuses when the unit is absent (exit 2) and tells you to run `install`; a failed
start adds the `loginctl enable-linger <user>` hint. It starts the unit but does not enable it at
login; run `systemctl --user enable sagemcom-daemon` (the `enable --now` form `install` prints does
both).

The unit is `Type=simple`, `Restart=on-failure`, `RestartSec=10`, `TimeoutStopSec=10`,
`UMask=0077`, and `WantedBy=default.target`. `ExecStart` names the installed binary and
`%h/.config/sagemcom/config.toml`. Linux logs to journald by default; set `logging.file` to write a
file, and `logging.filter` to change the level.

### 3.4 Keep it running after logout (optional, 24/7 opt-in)

```sh
loginctl enable-linger "$USER"
loginctl show-user "$USER" --property=Linger
```

Without linger the unit stops when the last session for the user ends. With it, the user manager
starts at boot and the unit keeps running. This is the documented opt-in; it is not the default and
the package does not enable it.

### 3.5 Verify

```sh
sagemcom daemon status
sagemcom daemon config show
journalctl --user -u sagemcom-daemon -f
```

---

## 4. Operate

| Task | macOS | Linux |
|---|---|---|
| Start | `sagemcom-daemon start` (or `launchctl bootstrap "gui/$(id -u)" <plist>`) | `sagemcom-daemon start` (or `systemctl --user start sagemcom-daemon`) |
| Stop | `launchctl bootout "gui/$(id -u)/ca.buckaway.sagemcom-daemon"` | `systemctl --user stop sagemcom-daemon` |
| Restart after a binary upgrade | `sagemcom-daemon uninstall && sagemcom-daemon install && sagemcom-daemon start` | `systemctl --user daemon-reload && systemctl --user restart sagemcom-daemon` |
| Status (service) | `launchctl print "gui/$(id -u)/ca.buckaway.sagemcom-daemon"` | `systemctl --user status sagemcom-daemon` |
| Status (product) | `sagemcom daemon status` | `sagemcom daemon status` |
| Logs | `tail -f ~/Library/Logs/sagemcom-daemon.log` (plus `.err.log`) | `journalctl --user -u sagemcom-daemon -f` (or the `logging.file` path) |
| Run one check now | `sagemcom daemon check-now` | `sagemcom daemon check-now` |
| Change config live | `sagemcom config set <key> <value>` (the daemon reloads; `restart_required` names the fields that need a restart) | same |
| Stop through the product | `sagemcom daemon stop` | `sagemcom daemon stop` |

`POST /v1/stop` responds 200, unlinks the socket and exits. The service manager may restart it if
`KeepAlive`/`Restart=on-failure` is set — use the service manager's stop for a durable stop.

---

## 5. Before you enable it — what the daemon will do

The ladder runs once per `interval_secs` and evaluates, in order: local link → modem TCP → modem WAN
via the API → internet sites. A link-down cycle changes nothing in the ladder. Otherwise the
cycle counts **one** failure if any of modem/WAN/sites failed. A success resets the counter. The
default outcome at `failure_threshold` consecutive failures depends on why the modem failed:

- **Modem off (the TCP probe fails).** The daemon calls `reboot()`, resets the counter, and enters
  `reboot_cooldown_secs`. An in-memory rolling 24 h window refuses the next reboot at
  `max_reboots_per_run`; because the window is in memory, a daemon restart clears it and the cap
  resets (**per daemon run**, `DESIGN.md` §10.3).
- **Modem API stuck (TCP answers, the API call fails with `Connection`, `Timeout`, `LoginTimeout`
  or `Tls`).** The daemon logs `the modem API is stuck`, sends **no** reboot (the reboot RPC uses
  the same hung endpoint), and makes no connection for `daemon.stuck_modem_cooldown_secs` (default
  `21600`, six hours). It resumes on its own with one attempt; a failure quarantines it for another
  full cooldown. The modem needs a power cycle. `0` disables the quarantine and keeps the
  failure/reboot ladder above.

With defaults the modem-off path is **5 minutes of sustained failure** before a reboot, at most once
per 30 minutes, and at most 12 reboots per daemon lifetime before a restart resets the count. Confirm
those numbers are what you want before enabling; a wrong `modem.host` looks exactly like a dead
modem, and the daemon will reboot a healthy one after five minutes (a modem that answers TCP but not
the API is quarantined instead).

The periodic timer is a second, independent reboot path. When `daemon.scheduled_reboot_secs` is
non-zero, the daemon reboots a healthy modem on that schedule even while the ladder is fine; it
bypasses `reboot_cooldown_secs`, but it consumes the same `max_reboots_per_run` per-run cap as a
failure reboot, so a timer can use up the budget a real outage needs. It still fires after a
link-down or aborted cycle, and it is skipped on a cycle that needs re-login. `0` disables it, which
is the default (`DESIGN.md` §10.3).

A weekly schedule is the local-time alternative. Set both weekly keys and keep
`scheduled_reboot_secs = 0`:

```toml
[daemon]
# Reboot every Saturday at 03:00 local time instead of the N-second timer.
scheduled_reboot_secs = 0
scheduled_reboot_weekday = "Sat"
scheduled_reboot_time = "03:00"
```

The weekday is `mon`..`sun` or a full English name, case-insensitive; the time is strict `HH:MM`,
24-hour, from `00:00` to `23:59`. Set **both** keys or leave **both** empty: exactly one is a config
error (exit 8, naming the missing key). The pair is also an error while `scheduled_reboot_secs > 0`,
because two schedules are ambiguous; set the seconds timer to `0` to use the weekly one. The first
fire is the next occurrence of that local weekday and time after the daemon starts — never at
startup. A manual `sagemcom daemon check-now` cycle and a cycle that needs re-login never fire it.
Local time comes from the system time zone and is DST-aware (`jiff`): a gap time moves forward, so
02:30 on a spring-forward day runs at 03:30. The weekly reboot consumes the same
`max_reboots_per_run` cap as a failure reboot.

The ladder never reboots because the laptop's Wi-Fi dropped: the link gate skips the cycle. The
periodic timer, when due, is unaffected. The daemon also does not count an auth error mid-run as a
failure; it logs, re-logs in, and takes no failure count.

---

## 6. Uninstall

Order matters: remove the user service **before** removing the package, because the unit lives in
your home and a root package script must not touch it.

macOS:

```sh
sagemcom-daemon uninstall          # bootout + remove the plist; leaves config and logs
sudo rm -rf /usr/local/bin/sagemcom /usr/local/bin/sagemcom-daemon \
  /usr/local/libexec/sagemcom /usr/local/share/sagemcom
sudo pkgutil --forget com.mbuckaway.sagemcom
# optional: rm -rf ~/.config/sagemcom ~/Library/Logs/sagemcom-daemon.*.log
```

Linux:

```sh
sagemcom-daemon uninstall          # disable --now + remove the user unit
sudo apt-get remove sagemcom       # or purge
# optional: rm -rf ~/.config/sagemcom
```

`remove` leaves no user service behind because `uninstall` already ran. If you skip it, the unit file
survives in `~/.config/systemd/user` and systemd will try to start a missing binary on next login
(`status=203/EXEC`).

---

## 7. Gotchas

| Symptom | Cause | Fix |
|---|---|---|
| Every cycle logs `the modem does not answer` while `ping`/`curl` work | macOS Local Network permission missing for the daemon bundle | `sagemcom-daemon authorize` and click Allow, or enable `Sagemcom Daemon` in System Settings → Privacy & Security → Local Network (§2.7) |
| `daemon socket not found` | service not started, or socket path differs | Check the service status and `control.socket_path`; the CLI reads it from `config.toml` |
| `status=203/EXEC` after an upgrade | unit points at a removed binary | `sagemcom-daemon uninstall` then `install`, or `systemctl --user daemon-reload` |
| LaunchAgent loads then exits immediately | config invalid (exit 8) or a rejected login (exit 3) | Read the `.err.log`; run `sagemcom config doctor` |
| Daemon stays up and logs `the modem API is stuck` | the modem's API is hung while its TCP port still answers; it needs a power cycle | Power-cycle the modem; the daemon makes no further connection for the configured cooldown (six hours by default, `daemon.stuck_modem_cooldown_secs`) and resumes on its own |
| `launchctl bootstrap` says "Bootstrap failed: 5: Input/output error" | a job with the same label is already loaded | `launchctl bootout "gui/$(id -u)/ca.buckaway.sagemcom-daemon"` then bootstrap again |
| Daemon reboots a healthy modem | wrong `modem.host`, or sites blocked by a captive portal / firewall | `sagemcom daemon check-now` and read the per-step result; fix the config |
| Daemon reboots a healthy modem on a schedule | `daemon.scheduled_reboot_secs` is non-zero, or the weekly pair `daemon.scheduled_reboot_weekday`/`_time` is set | For the periodic timer set `daemon.scheduled_reboot_secs = 0`; for the weekly one clear **both** weekly keys (the pair is both-or-neither, and a set pair requires `scheduled_reboot_secs = 0`, so zeroing the interval alone does not stop it); `sagemcom daemon config show` confirms it |
| Daemon never reboots a dead modem | link gate is down (no non-link-local address) | The skip is correct; fix the local link. Check `daemon status` for the last step result |
| `$XDG_RUNTIME_DIR` unset over SSH | user runtime dir is created at login | The daemon falls back to `~/.local/state/sagemcom/daemon.sock`; log in normally or set `control.socket_path` explicitly |
| Service stops at logout | user-level service | `loginctl enable-linger "$USER"` (Linux); macOS has no exact equivalent without a root agent |
| `apt-get remove` left a failing unit | `sagemcom-daemon uninstall` was skipped | Remove `~/.config/systemd/user/sagemcom-daemon.service` and run `systemctl --user daemon-reload` |
| Password visible in `ps` | password passed on a command line | Use `sagemcom config set modem.password --stdin`; the value belongs only in the 0600 config file. If you saw one, rotate it |

---

## 8. Checklist

- [ ] Binaries installed; `sagemcom --version` and `sagemcom-daemon --version` match the release.
- [ ] `~/.config/sagemcom/config.toml` is mode 0600 and has the right `modem.host` and `modem.user`.
- [ ] `modem.password` is set (from `config set --stdin`) and `sagemcom config doctor` exits 0.
- [ ] Config validates; password is accepted (a login succeeds).
- [ ] `sagemcom-daemon install` rendered the service file with absolute paths and no secret.
- [ ] macOS only: `sagemcom-daemon authorize` succeeded (the Allow prompt was answered); Linux needs
      no grant.
- [ ] `sagemcom-daemon start` started it (or the printed enable command was run by a human); the
      service is `running`/`loaded`.
- [ ] `sagemcom daemon status` answers; the socket is 0600.
- [ ] Logs show a successful startup line (with `max_reboots_per_run`), a login and a completed
      ladder cycle — in `~/Library/Logs/sagemcom-daemon.log` or `journalctl --user`.
- [ ] The operator has read §5 and accepts the reboot policy.

---

## 9. Keeping this file true

The paths, modes, unit keys, log paths and commands here change in the same PR as the packaging
templates, the daemon app bundle, the `install`/`authorize`/`start`/`uninstall` renderer, the logging
sink, or `CI-AND-RELEASE.md` §7. If a template key changes, this runbook and
the round-trip assertions in `CI-AND-RELEASE.md` §6.7 change together — the round-trip is what proves
this runbook is still executable.

---

## 10. Operator record

This runbook is executable; the acceptance has not run. The operator install on macOS ARM and on
Linux ARM/x86 is the RE13.P2 gate, and it is deferred with the same constraint as the live reboot:
the operator and the target machines are not available in this cycle.

`BLOCKING: operator install targets unavailable — the macOS ARM or Linux machine (or the operator) is missing.`

When the operator runs it, record one row per machine:

| Date | Platform | `sagemcom daemon status` observed | Service stopped and `uninstall` run | Nothing left running |
|---|---|---|---|---|
| _pending_ | macOS ARM | | | |
| _pending_ | Linux ARM/x86 | | | |

Rules for the record:

- Never start the ladder on a machine that can reach the real modem unless the operator has read §5
  and accepts the reboot policy. Use a `modem.host` that cannot reach a modem for the install check,
  or stop the service immediately after the status check.
- Redact anything sensitive; the record carries a date and an observed state, never a password.
- If the operator declines, this line stays open and RE13 stays `blocked` on P2; the agent-delivered
  P1 (`install`, `uninstall`, the goldens) is already proven by the test suite.
