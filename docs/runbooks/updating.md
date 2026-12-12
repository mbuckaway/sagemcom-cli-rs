# Runbook — install and update `sagemcom` / `sagemcom-daemon`

**Status:** the named package-manager paths exist. The cask and the apt repository are populated by
the release workflow, so nothing is installable until a release has been published.

**Decides:** how a consumer installs the tool on a supported platform for the first time, and how
they update it afterwards. There is **no CLI self-updater**: the package manager owns the binaries.

**Applies to:** any operator or user on macOS Apple Silicon or Linux `amd64`/`arm64`/`armhf`.

**Companions:** `docs/runbooks/daemon-install.md` (the user service), `docs/runbooks/release.md`
(publishing the cask and the apt repository), `docs/CI-AND-RELEASE.md` §6.

---

## The rules

1. **The package manager owns the binaries.** Do not copy a binary over an installed one, and do not
   run a second installer to "refresh" it.
2. **Verify before installing.** The macOS pkg is signed and notarized; the apt archive is signed by
   `sagemcom-archive-keyring.gpg`. The `curl | bash` path is convenience, not verification — download
   and read the script if you want to inspect it first.
3. **Updating the binaries does not restart the daemon.** Restart the service after an upgrade, or the
   old process keeps running until it is stopped.
4. **A downgrade is a package-manager operation.** macOS installs the previous pkg; Linux uses
   `apt-get install --allow-downgrades sagemcom=<version>` (`docs/runbooks/release.md` §11).

---

## 1. First install — macOS (Apple Silicon)

The release is a Homebrew cask backed by the signed, notarized `.pkg`. The tap is two-argument
because the repository has no `homebrew-` prefix:

```sh
brew tap mbuckaway/sagemcom-cli-rs https://github.com/mbuckaway/sagemcom-cli-rs
brew trust mbuckaway/sagemcom-cli-rs          # Homebrew 7: third-party casks need trust
brew install --cask sagemcom
sagemcom --version
sagemcom-daemon --version
```

The auto-tapping form is equivalent:

```sh
brew install --cask mbuckaway/sagemcom-cli-rs/sagemcom
```

Intel Macs are not supported: the payload is arm64-only and the cask declares
`depends_on arch: :arm64`.

## 2. First install — Linux (`amd64`, `arm64`, `armhf`)

The one-shot installer adds the apt repository and installs the package:

```sh
curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/install.sh | bash
sagemcom --version
sagemcom-daemon --version
```

It downloads `/usr/share/keyrings/sagemcom-archive-keyring.gpg`, writes the deb822 source
`/etc/apt/sources.list.d/sagemcom.sources` with `Signed-By:` pinned to that keyring, runs
`apt-get update`, and runs `apt-get install -y sagemcom`.

To inspect before running, download and read it, or pass `--dry-run`:

```sh
curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/install.sh -o /tmp/install.sh
less /tmp/install.sh
bash /tmp/install.sh --dry-run       # prints the commands, changes nothing
bash /tmp/install.sh
```

After the repository is configured, the package alone is enough:

```sh
sudo apt-get update
sudo apt-get install -y sagemcom
```

## 3. Update

macOS:

```sh
brew upgrade --cask sagemcom
sagemcom --version
```

Linux:

```sh
sudo apt update
sudo apt upgrade sagemcom
sagemcom --version
```

The three Linux architectures are `amd64`, `arm64` and `armhf`; the apt archive indexes all three.
The log path is `logging.file` and the level is `logging.filter` in `~/.config/sagemcom/config.toml`;
the default log is `~/Library/Logs/sagemcom-daemon.log` on macOS and journald on Linux
(`docs/DESIGN.md` §10.9). No environment variable sets either.

**Migration — the one config file:** `cli.toml`, `daemon.toml` and `.env` are gone. Run
`sagemcom config migrate` once (it reads the old files from the config directory or `--from <dir>`,
carries what it can, reports every dropped key, and writes `config.toml`), then
`sagemcom config set modem.password --stdin`. The old `daemon.max_reboots_per_day` key became
`daemon.max_reboots_per_run`; the loader rejects unknown keys, so a hand rename is also required if
you migrate the files yourself. A newer `schema_version`, an unknown key or an empty required key
exits 8.

## 4. Restart the daemon after an upgrade

The package upgrade replaces the binary; the running service keeps the old image. Restart it through
the service manager:

macOS:

```sh
sagemcom-daemon uninstall
sagemcom-daemon install
sagemcom-daemon authorize
sagemcom-daemon start
```

`sagemcom-daemon install` re-renders the service against the upgraded app bundle; `sagemcom-daemon
authorize` refreshes the Local Network grant marker. The bundle identifier is unchanged, so macOS
usually keeps the earlier decision and the prompt does not reappear; a denial still prints the System
Settings fallback.

Linux:

```sh
systemctl --user daemon-reload
systemctl --user restart sagemcom-daemon
```

`sagemcom-daemon install` is re-rendered so the service file points at the installed binary. The
config and log files are kept.

## 5. Verify

```sh
sagemcom --version
sagemcom daemon status
```

macOS: `tail -n 50 ~/Library/Logs/sagemcom-daemon.log`.
Linux: `journalctl --user -u sagemcom-daemon -n 50 --no-pager`.

If `daemon status` reports "daemon socket not found", the service is not running; read
`docs/runbooks/daemon-install.md` §7 before touching the service file.

## 6. Gotchas

| Symptom | Cause | Fix |
|---|---|---|
| `brew install` says the cask is from an untrusted tap | Homebrew 7 trust policy | `brew trust mbuckaway/sagemcom-cli-rs` |
| `brew upgrade --cask sagemcom` finds nothing | the cask PR for that release is not merged yet | Merge `chore/cask-<version>`, or wait for it |
| `apt-get update` reports `NO_PUBKEY` | the keyring is missing or stale after rotation | Re-run `install.sh` or re-fetch `sagemcom-archive-keyring.gpg` |
| `E: Package 'sagemcom' has no installation candidate` | the repository is not configured, or the host arch is not `amd64`/`arm64`/`armhf` | Re-run `install.sh`; check `dpkg --print-architecture` |
| daemon still reports the old version | the service was not restarted | Restart it (§4) |
| macOS install lands in `/usr/local/bin` | the pkg install location | Expected; the cask runs the pkg |
