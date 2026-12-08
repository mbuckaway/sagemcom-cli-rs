# sagemcom-cli-rs

Native, async Rust tooling for the Sagemcom F@st modem ("XMO JSON API"): a library crate
(`sagemcom-api`), a CLI (`sagemcom`), and a connectivity-monitoring daemon (`sagemcom-daemon`).

A port of [`python-sagemcom-api`](https://github.com/iMicknl/python-sagemcom-api) and
[`saltrouter-cli`](https://github.com/Flurin17/saltrouter-cli), parity-tested against both.

> **Status: RE8 complete; the daemon (RE10) is next.** The workspace builds, and the `sagemcom` CLI
> covers the oracle's 70-command surface: the flat reads (`get`, `tree`, `describe`, `commands`,
> `paths`, `status`, `info`, `hosts`, `wan`, `fiber`, `lan`, `dns`, `time`, `voice`, `usb`, `leds`),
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
> `--dry-run`. The daemon has no behaviour yet; RE10 starts it. The live-modem reboot test is
> deferred until every epic is complete and the operator is onsite.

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

The subcommands are the read and write leaves listed above, plus `sagemcom login` and
`sagemcom logout`. The global flags are `--host`, `--user`, `--password`, `--output`, `--config`,
`--env-file`, `--ca-cert` and `--insecure`. The `-o` selector accepts `json` (default), `pretty`,
`jsonl`, `tsv` and `raw`. Settings resolve from flags, then the environment, then `.env`, then
`cli.toml`, then the defaults (`192.168.1.1` and `admin`). `login` writes the session to the XDG
cache and `logout` clears it.

WARNING: `sagemcom get` opens a network connection to the host you give it. The default host
`192.168.1.1` is a real modem on that LAN. Point `--host` at a fake modem on loopback unless you
mean to touch the live device. Every write leaf accepts `--dry-run`, which prints the action and
sends nothing, and every destructive leaf (`delete`, `batch`, `rpc … reboot/reinitialize`,
`system reboot/factory-reset/password`, the delete leaves) exits 6 without `--yes`. No test writes
to a live modem or reboots one: the live-modem reboot test is deferred until every epic is complete
and the operator is onsite.

The daemon is not implemented yet; RE10 is the next epic.

## Quality gate

Run these before you open a pull request. They are the core `docs/CI-AND-RELEASE.md` §11 checks; the
audit note below records one flag correction.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --doc --workspace --locked

cargo nextest run -P unit --locked --no-fail-fast
cargo nextest run -P functional --locked --no-fail-fast
cargo +nightly-2026-11-05 llvm-cov clean --workspace
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P unit --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P functional --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov report --branch --json \
  --ignore-filename-regex 'src/main\.rs$' --output-path target/llvm-cov.json
jq -e '.data[0].totals.lines.percent >= 90
  and .data[0].totals.branches.percent >= 90
  and .data[0].totals.branches.count > 0' target/llvm-cov.json

cargo deny --locked --config deny.toml check
cargo audit
cargo machete
cargo hack check --rust-version --workspace --all-targets --locked
./scripts/fixtures-verify.sh
```

`cargo audit` takes no `--locked` flag in cargo-audit 0.23. If the local advisory database is stale
or malformed, run `cargo audit --db <path> --no-fetch` against an existing clone, or remove
`~/.cargo/advisory-db` and let the next run refetch it.

## Licence

MIT — see [`LICENSE`](LICENSE).
