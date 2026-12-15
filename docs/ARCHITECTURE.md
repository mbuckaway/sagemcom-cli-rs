# ARCHITECTURE.md — target architecture

Status: proposed (Phase 3 review pending)
Scope: the whole `sagemcom-cli-rs` product — library, CLI, daemon and their deployment.
Audience: implementers, reviewers, and the operator who runs the modem.

This document states **what** the system is and **why** it has this shape. `DESIGN.md` states
**how** each part is built. The authoritative plan is `ragman-hulkling-donna-troy.md`; the fact
base is `GROUND.md`, `PINS.md` and `source-inventory.md`.

## 0. Citation convention

Behaviour claims cite the pinned oracles. The trees are in `vendor/` (git-ignored), pinned by
`PINS.md`:

| Short form | Real file | Pin |
|---|---|---|
| `client.py:N` | `vendor/python-sagemcom-api/sagemcom_api/client.py` | v1.6.0 = `3759c4c` |
| `models.py:N` | `vendor/python-sagemcom-api/sagemcom_api/models.py` | v1.6.0 |
| `enums.py:N` | `vendor/python-sagemcom-api/sagemcom_api/enums.py` | v1.6.0 |
| `const.py:N` | `vendor/python-sagemcom-api/sagemcom_api/const.py` | v1.6.0 |
| `action_error_exception_handler.py:N` | `vendor/python-sagemcom-api/sagemcom_api/action_error_exception_handler.py` | v1.6.0 |
| `cli.py:N` | `vendor/saltrouter-cli/src/saltrouter_cli/cli.py` | `2a1303c` |
| `output.py:N` | `vendor/saltrouter-cli/src/saltrouter_cli/output.py` | `2a1303c` |
| `config.py:N` | `vendor/saltrouter-cli/src/saltrouter_cli/config.py` | `2a1303c` |
| `sr_client.py:N` | `vendor/saltrouter-cli/src/saltrouter_cli/client.py` | `2a1303c` |

A changed pin is a parity re-baseline, never a silent bump (`PINS.md`).

## 1. Purpose and scope

The product replaces two Python tools with one Rust workspace:

- **`sagemcom-api`** — an async library that speaks the Sagemcom F@st "XMO JSON API".
- **`sagemcom`** — a CLI with command-level parity to `saltrouter-cli`.
- **`sagemcom-daemon`** — a connectivity monitor that reboots the modem after sustained
  failure, and exposes a local control plane the CLI can drive.
- **`sagemcom-config`** — the one configuration schema, its loader, validator, template,
  atomic writer and dotted-key store, shared by both binaries.

The must-have operations are **reading the modem configuration** and **rebooting the modem**.

In scope:

- Full API parity with `python-sagemcom-api` v1.6.0, all four `EncryptionMethod` values,
  legacy `/cgi/json-req` and REST `/api/v1`, `ApiMode::AUTO`.
- Full command-surface parity with `saltrouter-cli` (70 leaf commands, 10 groups), including
  its output formats plus a `human` default, exit codes and redaction.
- One configuration file, `config.toml`, as the only setting source for both binaries, with
  `sagemcom config` as its only writer.
- A daemon ladder (link → modem → WAN → sites), cooldown, in-memory rolling reboot cap (per
  daemon lifetime), and a REST control plane over a Unix socket.

Out of scope:

- ICMP probes, root privileges, a root LaunchDaemon or system unit by default.
- crates.io publication of `sagemcom-api` or `sagemcom-config`.
- gRPC. It was investigated and rejected (ADR-005).
- A GUI or a hosted service.

## 2. Hard constraints

These are not preferences; they shape the design.

| # | Constraint | Consequence |
|---|---|---|
| C1 | **No agent may reboot the modem.** Live reboots are operator-only. | Every agent-run test mocks the reboot. The live reboot test is operator-gated, disruptive, and outside CI (`PINS.md:42-47`). The daemon, once the operator starts it, is the only automatic rebooter. |
| C2 | The CLI↔daemon control plane is **REST (axum) over a Unix socket**. | No `.proto`, no codegen, no HTTP/2 on a local channel. Debuggable with `curl --unix-socket`. |
| C3 | `sagemcom-api` and `sagemcom-config` are **internal workspace crates**. | No crates.io metadata, no semver promise to outsiders, one repository. |
| C4 | Rust **edition 2024**, `resolver = "3"`, virtual-root workspace with members in `crates/*`. | Matches `CODINGSTANDARDS-RUST.md:162` and `:387`. |
| C5 | Platforms: **macOS ARM only**, **Linux ARM and x86**. | No Windows code paths. Unix permissions and UDS are assumed. |
| C6 | No `unsafe`, no `unwrap`/`expect`/panic in production code. | `#![forbid(unsafe_code)]`; errors propagate; tests may panic. |
| C7 | **One `config.toml` is the only setting source.** | No environment variable sets a setting, and `modem.host`, `modem.user` and `modem.password` have no compiled default. A missing, loose, unknown-keyed or incomplete file stops both binaries with exit 8. `sagemcom config set` is the only way a setting changes. |
| C8 | The password lives in that 0600 file and in `SecretString` in memory; it never reaches a log, an error message or the control plane. | `GET /v1/config` redacts it; `--password` is a documented, process-list-visible one-run exception. |

## 3. Quality attributes

ATAM-style: each attribute has a scenario, a target, and the design response. Targets are goals
to be measured, not yet proven.

| Attribute | Scenario | Target | Design response |
|---|---|---|---|
| Functional parity | Operator runs any oracle command with the same inputs | Byte-exact where the three tier conditions hold; otherwise semantic equality | Typed models, fixture tests, oracle-exact redaction, parity tiers (`DESIGN.md` §5.6) |
| Correctness of auth | Login against SHA512, MD5, MD5_NONCE and NONE firmware | Digest and envelope accepted on hardware or fixture | One auth module with an explicit formula per method; Kani proofs on the pure digest functions |
| Security: secrets | Password and auth key appear in output, logs or cache | Never in a log, an error message or the control plane; only the 0600 config file and an explicit `--password` hold it | One 0600 config file; redaction by key suffix; `SecretString` in the daemon; cache file 0600; keyed-HMAC cache name. The session id and nonce live only in the 0600 cache and the oracle-parity `login` output. |
| Security: local control | Another local user tries to drive the daemon | Request refused | Socket mode 0600 plus peer-uid check where the OS exposes it |
| Reliability: no false reboot | Local cable/Wi-Fi unplugged | No reboot, ever | Link probe gates the ladder; link-down skips the cycle and leaves the counter unchanged |
| Reliability: bounded damage | Modem is genuinely down | At most one reboot per cooldown, at most 12 per rolling 24 h **per daemon lifetime** | Consecutive-failure counter, cooldown freeze, rolling cap (in-memory; cleared on restart) |
| Operability | Operator asks "what is the daemon doing?" | Answer in one command | `GET /v1/status`, structured logs, `sagemcom daemon status` |
| Maintainability | API transport changes | CLI and daemon need no edit | One-way dependency: both binaries depend on the library, never on each other |
| Portability | Build for macOS ARM, Linux ARM, Linux x86 | One source tree, no system TLS library | `reqwest` with a pure-Rust TLS backend; no OpenSSL, no platform-specific crypto |
| Performance | CLI one-shot command | Process start dominates; no extra runtime | `tokio` current-thread runtime in the CLI; one HTTP client per invocation |
| Simplicity | Review of a new module | No speculative layer | SIMPLECODE: one action primitive with policy flags, one CLI `commands` module, no trait per noun |

### 3.1 Trade-offs the design accepts

- **Async costs startup.** The CLI pays a small runtime cost to share one API crate with the
  daemon and to mirror the oracle's `aiohttp` behaviour. Accepted: one implementation, not two.
- **Parity keeps legacy quirks.** String-keyed error descriptions, `humps`-style decamelize,
  and compact JSON are carried forward. Accepted: parity is the product.
- **Four crates add manifest overhead.** Accepted: the boundaries are enforced by the compiler,
  and the user asked for a reusable API plus one shared schema.
- **One config file is shared.** Accepted: `host`/`user`/`password` are entered once, both
  binaries validate the same document, and a setting changes only through `sagemcom config set`.
  The cost is that the daemon and the CLI ship together and share one schema version.
- **A missing file is fatal.** Accepted: a fresh install must run `config init` and set the three
  required keys before any command reaches the modem. A silent default host, user or password
  would hide a misconfigured machine behind a plausible error.
- **No environment override for a setting.** Accepted: a container or a second site mounts a
  different file (`--config`) instead. One precedence order, no hidden second source, and no
  secret in an environment block that another process can read.
- **User-level services are not 24/7.** A LaunchAgent or `systemd --user` unit stops at logout.
  Accepted as the default; a root service is documented as the opt-in alternative.
- **A local REST channel is not authenticated by token.** Accepted: the socket is 0600 and
  same-user; a token would add a secret with no new boundary.

## 4. System context

![System context](architecture/fig-02-system-context.png)

*Source: [`architecture/fig-02-system-context.mmd`](architecture/fig-02-system-context.mmd).*

Actors and external systems:

- **Operator** — runs `sagemcom`, installs the service, and is the only human allowed to run a
  live reboot test.
- **Automation / CI** — runs tests. It uses mocked transports, never the live modem's reboot.
- **Sagemcom F@st modem** — the device under control. Two API surfaces: legacy
  `POST /cgi/json-req` (`const.py:3`) and REST `/api/v1` (`client.py:409,575-578,743-752`).
- **Internet hosts** — the daemon's site probes (`https://www.google.com/generate_204`,
  `https://cloudflare.com/cdn-cgi/trace`, `https://example.com`).
- **OS service manager** — `launchd` on macOS, `systemd --user` on Linux.
- **Local filesystem** — `config.toml` (0600), session cache, control socket, the macOS
  Local Network grant record, logs.

Trust boundaries:

1. **Operator ↔ CLI/daemon** — same user account. No elevation. Every setting comes from the
   operator's 0600 `config.toml`; nothing is inherited from the environment.
2. **CLI ↔ daemon** — Unix socket, mode 0600, peer uid must match.
3. **CLI/daemon ↔ modem** — LAN HTTP by default; HTTPS verifies certificates by default.
4. **Modem ↔ internet** — outside our control; the daemon observes it only through probes.

## 5. Workspace and crate graph

![Workspace and crate graph](architecture/fig-01-workspace-crates.png)

*Source: [`architecture/fig-01-workspace-crates.mmd`](architecture/fig-01-workspace-crates.mmd).*

### 5.1 The one-way dependency rule

```
sagemcom-api      <- no internal dependency
sagemcom-config   <- no internal dependency
sagemcom-cli      -> sagemcom-api, sagemcom-config
sagemcom-daemon   -> sagemcom-api, sagemcom-config
```

The two binaries never depend on each other. Shared code is the API library and the
configuration schema. If the CLI needs daemon behaviour, it calls the daemon's HTTP control
plane, not its Rust code. This keeps the daemon and CLI independently deployable and keeps the
library free of CLI concerns.

Build order is `sagemcom-api` → `sagemcom-config` → `sagemcom-cli` → `sagemcom-daemon`. The API
and config crates must compile and pass their tests before either binary starts.

### 5.2 Why four crates

- The **API crate** is the reusable unit. It has a present second consumer (the daemon), so it
  is not speculative.
- The **config crate** is the single schema. Both binaries read the same document, so a key
  cannot mean two things or default differently in the CLI and the daemon. It has two present
  consumers and no dependency on either.
- The **CLI crate** owns user-facing output and `clap`. Keeping it out of the library means the
  library never depends on terminal formatting or process exit.
- The **daemon crate** owns scheduling, probes, policy and the control plane. Keeping it out of
  the CLI means a long-running service does not link the command tree.

There is no fifth crate, no `xtask` crate and no generated crate in this phase. SIMPLECODE:
add one only when a present task needs it.

## 6. Components

![Containers and components](architecture/fig-03-containers.png)

*Source: [`architecture/fig-03-containers.mmd`](architecture/fig-03-containers.mmd).*

### 6.1 `sagemcom-api` — the data plane

| Component | Responsibility | Key oracle behaviour |
|---|---|---|
| Transport | One `reqwest::Client`; form POST; status mapping; TLS policy | Form field `req` = compact JSON (`client.py:299-310`); 400/404/other mapping (`client.py:254-266`) |
| Auth | Four encryption methods; nonce; auth key | `enums.py:10-13`; digests `client.py:151-197` |
| Session | Legacy `session-id`; REST cookie; owned vs borrowed; reset | Session reset on `XMO_INVALID_SESSION_ERR` (`client.py:279-283`) |
| Models | `Device`, `DeviceInfo`, `PortMapping`, `SpeedTestResult`, `WanStatus` | `models.py:11-190`; `WanStatus` is new, shaped from `cli.py:880-905` |
| Errors | `thiserror` enum matching the oracle hierarchy | `action_error_exception_handler.py:41-94`; `client.py:279-283` |
| Retry | Full / connector-only / none, plus an auth re-login layer | `client.py:232-251`, `:653-663` |
| Typed methods | `login`, `logout`, `get_device_info`, `get_hosts`, `get_value_by_xpath`, `set_value_by_xpath`, `reboot`, … | `client.py:555-895` |
| Action primitive | `get`/`set`/`add`/`delete`/arbitrary RPC with per-call policy | saltrouter `sr_client.py:88-96,191-211,328-331` |
| Redaction | Redact secrets in the library's own `Debug` output | Parity with `output.py:8-21` |

The library has no knowledge of terminal formats, exit codes, XDG paths, or the daemon. It is
usable by any Rust program.

### 6.2 `sagemcom-cli` — the management plane

| Component | Responsibility |
|---|---|
| Commands | One `commands` module over a `clap` derive tree; all 70 leaves + 10 groups |
| Output | `human` (default: per-command views with an ANSI palette), plus `json`, `pretty`, `jsonl`, `tsv`, `raw`; redact → filter → limit → project → render. `[output] format` defaults to `human`, `[output] color` to `auto`; `--output` and `--color` override them for one run, and the palette roles and defaults live in `sagemcom-config` (`[output.colors]`) |
| Config | `--config`, then `$XDG_CONFIG_HOME/sagemcom/config.toml`, then `$HOME/.config/sagemcom/config.toml`; one validated file |
| Configuration commands | `sagemcom config` with `init`, `path`, `list`, `get`, `set`, `migrate` and `doctor`; `set` is the only way a setting changes |
| Per-run overrides | `--host`, `--user`, `--password`; they never write the file |
| Session cache | XDG cache file, mode 0600, keyed-HMAC name, no TTL |
| Daemon client | `reqwest` over a Unix socket; `sagemcom daemon status`, `config show`, `reload`, `check-now`, `reboot`, `stop` |
| Exit mapping | `0..8`; 8 is a configuration failure |

The CLI owns the user-facing contract. It does not implement the XMO protocol; it calls the
library.

### 6.3 `sagemcom-daemon` — the control plane and the watchdog

| Component | Responsibility |
|---|---|
| Configuration | Loads the one `config.toml` through `sagemcom-config`; startup gate, `POST /v1/reload`, never writes the file |
| Scheduler | Ticks every `daemon.interval_secs`; runs one cycle at a time |
| Ladder | Link gate, modem TCP probe, WAN via API, site probes |
| Policy | Failure counter, cooldown, in-memory rolling 24 h reboot cap (cleared on restart) |
| Control plane | `axum` router over `UnixListener`; `/v1/*` endpoints |
| Service | Writes and installs a LaunchAgent plist or a `systemd --user` unit |
| Logging | `tracing` to journald on Linux, a 0600 file on macOS |

The daemon holds its own in-memory session. It never touches the CLI's session cache.

## 7. Data flows

### 7.1 Login and the encryption probe

![Login and encryption probe](architecture/fig-04-login-auth-flow.png)

*Source: [`architecture/fig-04-login-auth-flow.mmd`](architecture/fig-04-login-auth-flow.mmd).*

`login()` builds a nonce, a credential hash and an auth key, then POSTs a compact JSON envelope
as the form field `req` (`client.py:151-197,299-310`). In `ApiMode::AUTO` the client tries legacy
first and may fall back to REST (`client.py:612-629`). The encryption probe order is
MD5 → MD5_NONCE → SHA512, stopping early on `XMO_LOGIN_RETRY_ERR` (`client.py:594-640`).

### 7.2 One legacy action request

1. Generate a request id, a cnonce and an auth key.
2. Build the envelope with `id`, `session-id`, `priority`, `actions`, `cnonce`, `auth-key`
   (`client.py:299-308`).
3. Serialize compactly and form-encode as `req=<json>` (`client.py:310`).
4. POST to `/cgi/json-req`.
5. On 200, read `reply.error.description`. `XMO_REQUEST_NO_ERR`/`"Ok"` is success;
   `XMO_INVALID_SESSION_ERR` resets the session and raises; every other reply is returned to
   the caller, which maps request- and action-level errors (`client.py:266-283`).
6. For action-level errors, the handler inspects only when the request error is
   `XMO_REQUEST_ACTION_ERR` (`action_error_exception_handler.py:41-94`).

### 7.3 Typed read and the WAN status

Typed legacy reads go through the same primitive and then `humps.decamelize` the value before
building a model (`client.py:220-230`). REST reads bypass the primitive and parse `/api/v1`
payloads directly (`client.py:743-752,805-819`). `get_wan_status()` is a Rust-side addition: it
reads the `IP_DATA` interface and returns a typed `WanStatus` (shape from
`cli.py:522,880-905`). The exact xpath set is an open item (§10).

### 7.4 Reboot

Legacy reboot sends one action with `method: "reboot"`, `xpath: "Device"`,
`parameters: {"source": "GUI"}`, using the **non-idempotent** policy: retry only when the
connection could not be opened (`client.py:882-895`, `:241-251`). REST reboot posts
`/api/v1/device/reboot` (`client.py:884-886`).

The daemon may call this after its policy allows it. **No agent may call it.** Tests replace the
client with a mock that records the call and returns a synthetic acceptance; the live path is
operator-only (`PINS.md:42-47`).

### 7.5 Daemon cycle

![Daemon ladder](architecture/fig-05-daemon-ladder.png)

*Source: [`architecture/fig-05-daemon-ladder.mmd`](architecture/fig-05-daemon-ladder.mmd).*

![Daemon policy state machine](architecture/fig-06-daemon-state.png)

*Source: [`architecture/fig-06-daemon-state.mmd`](architecture/fig-06-daemon-state.mmd).*

One cycle runs the ladder in order. A missing local link **skips** the cycle and leaves the
counter unchanged. Otherwise the cycle counts at most **one** failure, whatever fails among
steps 2–4. A successful cycle resets the counter. At the threshold the daemon normally reboots,
resets the counter and enters cooldown. The exception is a modem that still answers its TCP probe
but whose API call failed with `Connection`, `Timeout`, `LoginTimeout` or `Tls`: when
`daemon.stuck_modem_cooldown_secs` is above zero the daemon marks it **stuck** instead — no reboot,
both timers deferred, and no connection for the cooldown (six hours by default). `0` keeps the
reboot ladder. The full rules are in `DESIGN.md` §10.

### 7.6 CLI to daemon control

![Control flow](architecture/fig-07-control-plane.png)

*Source: [`architecture/fig-07-control-plane.mmd`](architecture/fig-07-control-plane.mmd).*

The CLI reads `[control] socket_path` from the one `config.toml`, opens a `reqwest` request
against the Unix socket, and decodes a JSON response. `sagemcom daemon reload` asks a running
daemon to re-read that file; the daemon never writes it and never listens on TCP. The endpoint
table is in `DESIGN.md` §11.

## 8. Deployment

![Deployment topology](architecture/fig-08-deployment.png)

*Source: [`architecture/fig-08-deployment.mmd`](architecture/fig-08-deployment.mmd).*

### 8.1 macOS ARM

- Binary: `sagemcom-daemon`, installed by the operator through the Homebrew cask
  (`brew install --cask sagemcom`, from the tap in this repository) or `cargo install --path`.
- App bundle: `/usr/local/libexec/sagemcom/sagemcom-daemon.app`, identifier
  `ca.buckaway.sagemcom-daemon`, `LSUIElement`. The service runs its executable so macOS records the
  Local Network decision against a bundle identity; the bare `/usr/local/bin/sagemcom-daemon` stays
  for the operator commands. A source build has no bundle and falls back to the bare binary.
- LaunchAgent: `~/Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist`.
- Keys: `RunAtLoad = true`, `KeepAlive = true`, `Umask = 077`, `ProgramArguments` = the bundle
  executable (`/usr/local/libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon`) +
  `--config` path. The plist stores the umask as the decimal integer `63` (`0o077`); launchd reads
  an integer as decimal.
- Logs: `StandardErrorPath` under `~/Library/Logs/`, mode 0600; the daemon writes its own
  rotating `~/Library/Logs/sagemcom-daemon.log` (0600).
- Socket: `~/Library/Application Support/sagemcom/daemon.sock`, mode 0600.
- Config: `~/.config/sagemcom/config.toml`.
- Configure: `sagemcom config init`, then `sagemcom config set modem.host|modem.user|modem.password`.
  The pkg cannot do this: its scripts run as root, `config init` refuses to run as root, and root
  is exempt from the Local Network privacy check, so the per-user file and the grant must come
  from the operator's account.
- Grant record: `local-network-grant` beside the socket, mode 0600, holding `v1 <epoch>
  <bundle-id> <bundle-path>`. The daemon refuses to start (exit 8) when the record is missing,
  malformed, or names another bundle id or path. The record proves that `authorize` ran on this
  machine; it cannot prove that the permission is active, because macOS exposes no API for that.
- Install/authorize/start: `sagemcom-daemon install`, then `sagemcom-daemon authorize` (answer the
  one-time Local Network prompt), then `sagemcom-daemon start` (or
  `launchctl bootstrap gui/$UID <plist>`). Uninstall:
  `launchctl bootout gui/$UID/ca.buckaway.sagemcom-daemon`.
- No `plist` crate, no `sd-notify`: the plist is a static template with substituted paths.

### 8.2 Linux ARM and x86 (`arm64`, `amd64`, `armhf`)

- Package: the signed apt repository on GitHub Pages (`amd64`, `arm64`, `armhf`); `install.sh` adds
  the keyring and the deb822 source.
- Unit: `~/.config/systemd/user/sagemcom-daemon.service`.
- `ExecStart` = binary + `--config %h/.config/sagemcom/config.toml`.
- Configure: `sagemcom config init` plus the three `config set` keys, then `sagemcom-daemon install`.
- `Restart=on-failure`, `TimeoutStopSec=10`, `Type=simple` (no notify socket).
- Logs: journald (`journalctl --user -u sagemcom-daemon`); no file by default.
- Socket: `$XDG_RUNTIME_DIR/sagemcom-daemon.sock`, mode 0600.
- Enable/start: `sagemcom-daemon install` then `sagemcom-daemon start` (or
  `systemctl --user daemon-reload && systemctl --user enable --now sagemcom-daemon`).
- Survive logout (optional): `loginctl enable-linger $USER`.

### 8.3 Permissions

| Path | Mode | Why |
|---|---|---|
| `config.toml` | 0600 | Holds the modem password |
| `sagemcom` config directory | 0700 | No other user may read or replace the file |
| Local Network grant record | 0600 | Names the bundle and path that earned the grant |
| Session cache file | 0600 | Contains a session id and nonce |
| Cache HMAC key | 0600 | Derives the cache file name |
| Control socket | 0600 | Same-user only |
| Daemon log (macOS) | 0600 | May contain host names and errors |

### 8.4 The 24/7 caveat

User-level services stop when the user logs out. The default install is user-level because it
needs no root and no ICMP. An operator who needs 24/7 coverage installs a root LaunchDaemon or a
system unit; that is documented as an alternative, not the default.

## 9. Architecture decisions

Each record is an ADR in miniature: context, decision, options, consequences.

### ADR-001 — One repository, four crates, no crates.io

- **Context:** The library, CLI and daemon share a protocol and a release cadence. The user asked
  for one repository.
- **Decision:** A virtual-root Cargo workspace with `crates/sagemcom-api` (lib),
  `crates/sagemcom-config` (lib), `crates/sagemcom-cli` (bin `sagemcom`),
  `crates/sagemcom-daemon` (bin `sagemcom-daemon`). The API and config crates are internal.
- **Options:** Three repositories with `sagemcom-api` on crates.io — rejected: release
  coordination and a semver promise for a single-user tool. One crate with three binaries —
  rejected: the library boundary would not be enforced.
- **Consequences:** One `cargo test`, one lockfile, one CI. The API and config crates cannot be
  reused outside this repo without a later publish decision.

### ADR-002 — Async runtime with tokio and reqwest

- **Context:** The API oracle is `aiohttp`; the daemon needs timers, signals and a listener.
- **Decision:** `tokio` + `reqwest`, one shared async client library. The daemon uses a
  multi-thread runtime; the CLI uses a current-thread runtime.
- **Options:** A sync client with `ureq` — rejected: the porting runbook bans `ureq` in an async
  app, and the daemon would need threads for probes. Blocking calls inside async — rejected.
- **Consequences:** A runtime dependency in the CLI. One protocol implementation for both
  binaries.

### ADR-003 — All four encryption methods plus REST and AUTO

- **Context:** The must-have target is a Salt Fiber Box (SHA512), but parity requires the full
  matrix.
- **Decision:** Implement `MD5`, `MD5_NONCE`, `SHA512`, `NONE` and `ApiMode::AUTO` with
  legacy-first, REST fallback.
- **Options:** SHA512 only (the CLI oracle's subset) — rejected: violates full-parity scope.
  Legacy only — rejected: loses the newest firmware path.
- **Consequences:** More test matrix. The REST path is the least hardware-tested and carries
  residual risk (§10).

### ADR-004 — Three-way retry policy

- **Context:** The oracle has two transport policies and one auth layer; the CLI oracle is
  single-attempt.
- **Decision:** One action primitive with an explicit policy: `Full` (idempotent),
  `ConnectorOnly` (reboot, speed test), `None` (CLI parity). The auth/session re-login layer is
  separate.
- **Options:** One global retry count — rejected: it would retry a reboot after a dropped
  connection, which can reboot twice. Per-method decorators — rejected: hidden control flow.
- **Consequences:** Callers must choose a policy. The default is safe (idempotent-only).

### ADR-005 — REST over a Unix socket, not gRPC

- **Context:** The CLI must read status, and ask the daemon to re-read its configuration, on the
  same machine.
- **Decision:** `axum` JSON REST over a `UnixListener`, versioned `/v1`.
- **Options:** gRPC (`tonic` + `prost`) — rejected: a `.proto`, codegen, HTTP/2 and generated
  stubs are more moving parts with no benefit when JSON never leaves localhost. A bespoke
  line protocol — rejected: no tooling, no `curl` debugging.
- **Consequences:** Hand-written request/response types. `curl --unix-socket` works for support.

### ADR-006 — Unprivileged ladder with a link gate

- **Context:** The daemon must not reboot the modem because a laptop's Wi-Fi dropped.
- **Decision:** Probe local link → modem TCP → WAN via API → internet sites. No ICMP. Link down
  skips the cycle.
- **Options:** ICMP ping — rejected: filtered on many networks and needs
  `ping_group_range`/root. A WAN-gateway probe — rejected: CMTS/BRAS often do not answer
  TCP/HTTP.
- **Consequences:** A local link fault never reboots. An ISP fault that still answers the modem
  is detected by the WAN and site steps.

### ADR-007 — User-level service by default

- **Context:** The daemon needs no root for TCP/HTTP probes.
- **Decision:** LaunchAgent on macOS, `systemd --user` on Linux. Root services are a documented
  opt-in.
- **Options:** Root LaunchDaemon/system unit from day one — rejected: unnecessary privilege,
  harder install, against the unprivileged decision.
- **Consequences:** The service stops at logout. `loginctl enable-linger` mitigates it on Linux;
  macOS has no exact equivalent without a root agent.

### ADR-008 — One configuration file, no environment setting source

- **Context:** The first design split settings across `cli.toml`, `daemon.toml` and the
  environment (`.env` for the password). The CLI and the daemon described the same modem twice,
  and an operator could not see in one place what a run would use.
- **Decision:** One `config.toml` at `$XDG_CONFIG_HOME/sagemcom/config.toml` (else
  `~/.config/sagemcom/config.toml`), mode 0600, with seven sections and a `schema_version`. Both
  binaries link `sagemcom-config` and validate the same document. `modem.host`, `modem.user` and
  `modem.password` have no defaults. `sagemcom config set` is the only way a setting changes; the
  daemon re-reads the file on `POST /v1/reload`. No environment variable sets a setting; `--host`,
  `--user` and `--password` are one-run overrides only.
- **Options:** Keep the two files and the environment password — rejected: two schemas drift, the
  host and user are entered twice, and an environment secret is invisible to an audit. One file
  that keeps environment overrides — rejected: two precedence rules and a hidden second source. A
  per-user file that the installer writes — rejected: the macOS pkg runs as root, and root is
  exempt from the Local Network privacy check, so it can neither create the operator's file nor
  earn the grant.
- **Consequences:** This **reverses** the earlier two-file decision. A fresh install is an operator
  sequence (`config init` plus three `config set` commands), and both binaries exit 8 on a missing,
  loose, unknown-keyed or incomplete file. The password is now on disk, protected by mode 0600 and
  the redaction rules instead of by absence.

### ADR-009 — No agent-issued reboot

- **Context:** A live reboot drops the link and is disruptive. The user forbade it.
- **Decision:** The reboot path is present in the library and CLI, but agent-run tests always
  mock it. The live reboot acceptance test is operator-only and not in CI.
- **Options:** A compile-time feature that removes reboot — rejected: the product must ship the
  capability, and a feature gate would create an untested build. A runtime "no reboot" flag —
  rejected: the daemon needs the capability in production.
- **Consequences:** The reboot request shape is proven by fixtures and `--dry-run`; the live
  behaviour can be proven by an optional operator drill.

### ADR-010 — Keyed-HMAC session-cache name

- **Context:** The oracle names the cache file with `sha512(base_url|user|sha512(password))[:16]`
  (`sr_client.py:151-155`). That is a password verifier on disk.
- **Decision:** Name the file with `HMAC-SHA512(key, base_url|user|sha512(password))[:16]`, where
  `key` is a random 32-byte value stored once in a 0600 file.
- **Options:** Keep the oracle derivation — rejected: a fast offline password check. A random
  opaque id with an index file — rejected: extra state.
- **Consequences:** Non-user-observable behaviour differs from the oracle. The cache survives
  restarts because the key persists. `PARITY.md` records this as the one deliberate deviation.

## 10. Risks and open items

| Item | Risk | Mitigation / owner |
|---|---|---|
| REST `/api/v1` hardware coverage | Lowest-tested path; cookie name is firmware-defined | Fixture tests plus a REST smoke test when matching hardware exists; record `OPEN:` |
| `WanStatus` xpath set | The daemon's WAN step depends on it | Derive from `cli.py:522,880-905`; validate against the live box; fall back to "unknown" |
| `pyhumps` acronyms | `SNMP`, `CLID`, `gui_firmware_version` may not map as expected | Verify with `uv run python` before locking serde names; keep unknown fields ignored |
| `gui_xpaths.json` provenance | 368 KB derived from firmware JS | Do not bundle until assessed; `paths` degrades with a clear error |
| User-level 24/7 | Stops at logout | Document root-service alternative |
| Daemon has no Python oracle | New behaviour, no parity rows | Treat as a self-spec cutover criterion; unit + fake-modem tests |
| Byte-exact tier assumptions | Float formatting, key order, escaping | Prove on fixtures; downgrade to semantic with a recorded rationale |

## 11. Traceability

| Plan decision | Where realised |
|---|---|
| 1 Full parity | §1, §6.1, §6.2, `DESIGN.md` §5, §12 |
| 2 Full auth matrix + AUTO | ADR-003, §7.1, `DESIGN.md` §6 |
| 3 Async runtime | ADR-002, `DESIGN.md` §3 |
| 4 Repo governed by runbook | Out of this document; the new-cli-repo runbook |
| 5 Unprivileged daemon | ADR-006, ADR-007, §8 |
| 6 One repo, no crates.io | ADR-001, §5 |
| 7 REST/UDS control plane, one config | ADR-005, ADR-008, §7.6, `DESIGN.md` §11–12 |
| 8 Agent never reboots | C1, ADR-009, §7.4, `DESIGN.md` §15.4 |
