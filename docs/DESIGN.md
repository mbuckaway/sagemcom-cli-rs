# DESIGN.md — detailed design

Status: proposed (Phase 3 review pending)
Companion: `ARCHITECTURE.md` (what and why). This document is the how.

Citation convention is the same as `ARCHITECTURE.md` §0. `client.py`, `models.py`, `enums.py`,
`const.py` and `action_error_exception_handler.py` are the python-sagemcom-api v1.6.0 oracle.
`cli.py`, `output.py`, `config.py` and `sr_client.py` are the saltrouter-cli `2a1303c` oracle.

## 0. Diagram index

| Figure | Viewpoint | Source | Rendered |
|---|---|---|---|
| 1 | Workspace and crate graph | [`architecture/fig-01-workspace-crates.mmd`](architecture/fig-01-workspace-crates.mmd) | [SVG](architecture/fig-01-workspace-crates.svg) · [PNG](architecture/fig-01-workspace-crates.png) |
| 2 | System context (C4 L1) | [`architecture/fig-02-system-context.mmd`](architecture/fig-02-system-context.mmd) | [SVG](architecture/fig-02-system-context.svg) · [PNG](architecture/fig-02-system-context.png) |
| 3 | Containers and components (C4 L2) | [`architecture/fig-03-containers.mmd`](architecture/fig-03-containers.mmd) | [SVG](architecture/fig-03-containers.svg) · [PNG](architecture/fig-03-containers.png) |
| 4 | Legacy login and encryption probe | [`architecture/fig-04-login-auth-flow.mmd`](architecture/fig-04-login-auth-flow.mmd) | [SVG](architecture/fig-04-login-auth-flow.svg) · [PNG](architecture/fig-04-login-auth-flow.png) |
| 5 | Daemon ladder, one cycle | [`architecture/fig-05-daemon-ladder.mmd`](architecture/fig-05-daemon-ladder.mmd) | [SVG](architecture/fig-05-daemon-ladder.svg) · [PNG](architecture/fig-05-daemon-ladder.png) |
| 6 | Daemon policy state machine | [`architecture/fig-06-daemon-state.mmd`](architecture/fig-06-daemon-state.mmd) | [SVG](architecture/fig-06-daemon-state.svg) · [PNG](architecture/fig-06-daemon-state.png) |
| 7 | CLI to daemon control flow | [`architecture/fig-07-control-plane.mmd`](architecture/fig-07-control-plane.mmd) | [SVG](architecture/fig-07-control-plane.svg) · [PNG](architecture/fig-07-control-plane.png) |
| 8 | Deployment topology | [`architecture/fig-08-deployment.mmd`](architecture/fig-08-deployment.mmd) | [SVG](architecture/fig-08-deployment.svg) · [PNG](architecture/fig-08-deployment.png) |

Each `.mmd` is the source of truth. Re-render after an edit; do not edit an image by hand.

## 1. Crate and module layout

```
crates/
  sagemcom-api/
    Cargo.toml
    src/
      lib.rs          public surface, crate docs, forbid(unsafe_code)
      client.rs       Client, ClientConfig, login/logout, typed methods
      transport.rs    Transport trait, ReqwestTransport, request/response types
      auth.rs          EncryptionMethod, nonce, digests, auth key
      session.rs      Session, ApiMode state, REST cookie map
      action.rs       Action, WireAction, ActionOutcome, the primitive
      retry.rs        RetryPolicy, retry loop, auth re-login layer
      models.rs       Device, DeviceInfo, PortMapping, SpeedTestResult, WanStatus
      errors.rs       ApiError, transport and protocol mapping
      redact.rs       Debug redaction for secrets
  sagemcom-config/
    Cargo.toml
    src/
      lib.rs          the one schema and the crate docs, forbid(unsafe_code)
      schema.rs       Config, its seven sections, defaults, wire form
      load.rs         strict TOML parser with dotted-key errors
      validate.rs     value-by-value rules and the operator fix
      keys.rs         dotted-key get/set/list and the redacted password
      template.rs     the documented template renderer
      save.rs         atomic 0600 write with a 0700 parent
      migrate.rs      the old cli.toml/daemon.toml mapper
      grant.rs        the macOS Local Network grant record
      paths.rs        platform default paths
      secret.rs       the password wrapper
  sagemcom-cli/
    Cargo.toml
    src/
      main.rs         runtime, top-level error handling
      cli.rs          clap root, global flags, command registration
      commands.rs     every leaf command and group (one module, by decision)
      output.rs       redact, filter, limit, project, render
      output/human.rs generic human layout, palette, ANSI roles, HumanView
      output/human/views.rs  view dispatch and shared table/key-value helpers
      output/human/views/    device.rs, net.rs, meta.rs per-family layouts
      config.rs       one config.toml: path, load, three per-run flags
      cache.rs        XDG session cache, keyed-HMAC name
      daemon_client.rs REST client over the Unix socket
      exit.rs         error to exit-code mapping (0..8)
  sagemcom-daemon/
    Cargo.toml
    src/
      main.rs         startup, signal loop, shutdown
      config.rs       loads the one config.toml; startup gate and reload
      logging.rs      stdout plus one rotating log file (tracing writer)
      ladder.rs       one cycle, pure decision function
      probes.rs       local link, TCP, HTTP site probes
      policy.rs       counter, cooldown, rolling cap (pure arithmetic)
      schedule.rs     weekly weekday/time parse, next local occurrence (pure)
      state.rs        shared status snapshot
      control.rs      axum router over the Unix socket
      service.rs      renders the packaging/*.in templates; install, start, and uninstall
```

As built in RE11, the crate also holds `client.rs` (the `ModemClient` seam over the API client and
the auth-error classification) and `daemon.rs` (startup, the cycle loop, the WAN step and the
actuator call). `state.rs` and `control.rs` land with RE12; the loop's own state lives in `Policy`
and `Daemon`.

Rules:

- One module per named idea. No file exists without a present caller.
- `lib.rs` declares `#![forbid(unsafe_code)]`. Both binaries do the same.
- The API crate never imports `clap`, `axum`, `tracing` or XDG helpers.
- The config crate owns the schema, so the CLI and the daemon cannot drift; it imports neither
  binary, and only the CLI's `config` group calls its writer.
- The CLI never imports `axum` in production code (dev-dependencies for the fake modem are
  allowed), `getifaddrs`, `tokio::signal` or the daemon crate.
- The daemon does not import the CLI's command tree. It uses `clap` only for its own `install`,
  `authorize`, `start` and `uninstall` subcommands.

## 2. Workspace manifest and toolchain

```toml
# Cargo.toml (virtual root)
[workspace]
resolver = "3"
members = [
  "crates/sagemcom-api",
  "crates/sagemcom-cli",
  "crates/sagemcom-config",
  "crates/sagemcom-daemon",
]

[workspace.package]
edition = "2024"
rust-version = "1.88"     # edition 2024 plus let chains
version = "0.1.0"
license = "MIT"
repository = "https://github.com/mbuckaway/sagemcom-cli-rs"

[workspace.dependencies]
# Versions are locked in the first code PR; these are the intended majors.
tokio = { version = "1", features = ["rt", "rt-multi-thread", "macros", "time", "net", "signal", "sync", "io-util"] }
reqwest = { version = "0.12.23", default-features = false, features = ["json", "rustls-tls"] }
axum = "0.8"
serde = { version = "1", features = ["derive"] }
serde_json = { version = "1", features = ["preserve_order"] }
toml = "0.8"
clap = { version = "4", features = ["derive"] }
thiserror = "2"
anyhow = "1"
md-5 = "0.10"
sha2 = "0.10"
hmac = "0.12"
rand = "0.9"
percent-encoding = "2"
backon = "1"
getifaddrs = "0.6.2"
secrecy = "0.10"
dotenvy = "0.15"
tracing = "0.1"
tracing-subscriber = "0.3"

[profile.release]
lto = "thin"
codegen-units = 1
strip = "symbols"
```

Manifest rules from `CODINGSTANDARDS-RUST.md:162` and `:387`:

- `edition.workspace = true` in every member; no member sets its own edition.
- `[workspace.dependencies]` uses `default-features = false`; members inherit and may not
  re-enable defaults. Features are chosen once, at the workspace.
- `workspace.metadata` carries no release automation in this phase.
- The API crate has no `publish` key and no `crates.io` metadata. It is internal (ADR-001).
- The config crate is internal too (`publish = false`). It depends on `serde`, `serde_json`,
  `toml`, `thiserror`, `if-addrs` (interface validation) and `jiff` (time-zone validation); it
  imports no binary, no transport and no network type.
- `anyhow` is allowed in binaries only. The library returns typed errors.
- `hmac` is exact-pinned at `=0.12.1` (RustCrypto; MIT OR Apache-2.0; crates.io; no `build.rs`,
  no proc-macro, no `unsafe`). HMAC-SHA512 is absent from `std` and `reqwest`, and the session-cache
  key needs it (ADR-010).
- `jiff` is exact-pinned at `=0.2.46` (crates.io; `Unlicense OR MIT`; no `build.rs`; the only
  proc-macro it can pull in, the optional `jiff-static`, is not enabled by the chosen features).
  The features are `std`, `tz-system` and `tzdb-zoneinfo`. `jiff-core` holds one live `unsafe`
  block (an unchecked UTF-8 view over its fixed-capacity string), and `jiff` itself keeps a
  tagged-pointer `TimeZone` repr, so the audit surface is these two crates, not `std`. `std` has no
  timezone database, and no other workspace dependency (`tokio`, `reqwest`) can read the system zone
  or apply its daylight-saving rules, so the weekly timer (§10.3) needs `jiff` for the local
  weekday/time conversion.

Lints: `cargo clippy -- -D warnings`; `rustdoc -D warnings`; `cargo deny` with `deny.toml`;
`cargo machete` for unused dependencies; `cargo hack --rust-version` for the MSRV check.

## 3. Async runtime and I/O

### 3.1 Runtime profiles

| Process | Runtime | Why |
|---|---|---|
| `sagemcom` | `tokio::runtime::Builder::new_current_thread().enable_all()` | One command per process; no parallelism needed |
| `sagemcom-daemon` | `#[tokio::main(flavor = "multi_thread")]`, default workers | Timers, probes, listener and signal handling run together |

The library never builds a runtime. It exposes `async fn`s; the caller provides the runtime.

### 3.2 HTTP client

One `reqwest::Client` per process, cloned through `Arc` where needed.

| Setting | Value | Source |
|---|---|---|
| API request timeout | `connection.timeout_secs`, default 30 s, in the CLI; the daemon's transport keeps the library's 15 s default | `DEFAULT_TIMEOUT = 15` (`const.py:5`) |
| Probe timeout | `daemon.probe_timeout_secs`, default 5 s | Schema default |
| Redirects | Follow off (`Policy::none`) | Design decision: a POST to `/cgi/json-req` must not silently become a GET elsewhere. Oracle redirect behaviour is unenumerated; flagged in §17. |
| TLS | `connection.verify_tls` (true) and `connection.ca_cert` (empty): the CLI applies both, the daemon uses the verified default | Parity with both oracles (`verify_ssl=True`) |
| TLS backend | Pure Rust (rustls) | No OpenSSL/system TLS at build time; portability |
| Proxy | API client disables environment proxies; site probes keep defaults | A LAN modem should not go through `HTTP_PROXY` |
| User agent | `Python_Sagemcom` | `DEFAULT_USER_AGENT` (`const.py:6`) |

The timeout is a total request timeout, not an idle timeout. The CLI builds its transport from
`[connection]`, so a slow modem raises it in one place; the daemon's startup transport uses the
library default and its WAN step inherits it. Steps 2 and 4 of the ladder use the shorter probe
timeout.

### 3.3 Transport trait

`async-trait` is banned. Use an explicit boxed future, which also lets `mockall` mock it:

```rust
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Transport: Send + Sync {
    fn execute<'a>(&'a self, request: HttpRequest) -> BoxFuture<'a, Result<HttpResponse, TransportError>>;
}

pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub form: Vec<(String, String)>, // "req" for legacy; login/password for REST
    pub headers: Vec<(String, String)>,
}

pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}
```

The real implementation converts `HttpRequest` to a `reqwest::RequestBuilder`, calls
`.form(&self.form)` for form posts, and reads the full body. Tests implement `Transport` with
`mockall` and assert the exact request.

The transport returns bytes, not text. JSON decoding handles the oracle's lossy-UTF-8 fallback:
try strict UTF-8, and on failure decode with `String::from_utf8_lossy` (`client.py:268-274`).

### 3.4 Concurrency and cancellation

- The daemon runs at most one ladder cycle. The loop awaits each cycle inline and then sleeps for
  the interval (`sleep_until`, recomputed from the shared config each iteration): a cycle never
  overlaps another, and a cycle that overruns delays the next one instead of queueing a tick.
  `POST /v1/check` and `POST /v1/reboot` take the same shared `cycle_lock` with `try_lock` and
  return 409 while a cycle runs.
- Control handlers read status under a short `RwLock`; they never hold it across `.await`. The lock
  order is fixed: `cycle_lock` → config snapshot (released) → policy (sync, released) → client
  (awaited) → status (last).
- Shutdown uses `tokio::sync::watch<bool>`. The main loop selects on the sleep deadline, the watch
  receiver, and `tokio::signal::unix::signal(SIGTERM/SIGINT)`; the control server's graceful
  shutdown watches the same channel.
- An in-flight probe is cancelled by dropping the future at the `select!` point. `reqwest`
  cancels the request when the future is dropped.
- Hashing and JSON are microsecond-scale; no `spawn_blocking`. Config writes are a few KB and
  happen only on a control request; a synchronous write is acceptable and simpler.

## 4. Wire contract

### 4.1 Legacy request

```rust
#[derive(Serialize)]
struct Envelope<'a> {
    request: EnvelopeBody<'a>,
}

#[derive(Serialize)]
struct EnvelopeBody<'a> {
    id: u32,
    #[serde(rename = "session-id")]
    session_id: i32,
    priority: bool,
    actions: &'a [WireAction],
    cnonce: u32,
    #[serde(rename = "auth-key")]
    auth_key: &'a str,
}

#[derive(Serialize, Clone)]
pub struct WireAction {
    pub id: u32,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xpath: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<serde_json::Value>,
}
```

- `session-id` is an integer (`client.py:302` casts `int`).
- `priority` is `false` for every normal request (`client.py:303`; saltrouter sets the same).
- Action ids are assigned at send, in order (`sr_client.py:201`).
- Serialization is compact: `serde_json::to_string` writes no spaces, matching
  `separators=(",", ":")` (`client.py:310`).
- The body is `application/x-www-form-urlencoded` with one field, `req`. `.form()` produces
  this. Tests decode `req` and compare the JSON value, not the percent-encoding.
- XPath values are URL-encoded with the safe set `"/=[]'@\""` before they enter `parameters`
  (`client.py:678,722`). Python's `quote` also always leaves `_.-~` unencoded. Use an explicit
  `AsciiSet` that removes both the always-safe characters and the oracle's safe set from
  `NON_ALPHANUMERIC`.
- `logOut` sends only `method` and `id`; no xpath (`client.py:580-582`).

### 4.2 Legacy response

```
reply
  error { code, description }
  actions[]
    error { code, description }
    callbacks[]
      parameters { value | ... }
```

- Success request descriptions: `XMO_REQUEST_NO_ERR` or `"Ok"` (`client.py:267`).
- `XMO_INVALID_SESSION_ERR` resets session id, nonce and request id, then raises
  (`client.py:279-283`).
- Non-200 status maps 400 → `BadRequest`, 404 → `UnsupportedHost`, else `Unknown`
  (`client.py:256-264`).
- Action-level errors are read only when the request description is
  `XMO_REQUEST_ACTION_ERR` (`action_error_exception_handler.py:50-66`).
- `ignore_unknown_paths` suppresses `XMO_INVALID_PATH_ERR` and `XMO_UNKNOWN_PATH_ERR` only
  (`action_error_exception_handler.py:60-63`).
- getValue with a predicate may return one callback per matching node. One value → scalar;
  several → array (`sr_client.py:285-294`).

### 4.3 REST

- `POST /api/v1/login` with form `login`, `password` (`client.py:404-411`).
- `POST /api/v1/logout` with `_` (`client.py:575-578`).
- `GET /api/v1/device`, `GET /api/v1/home`, `GET /api/v1/hosts`,
  `POST /api/v1/device/reboot` (`client.py:743-752,805-819,882-886`).
- 200/204 success; 401/403 → `Unauthorized`; 404 → `UnsupportedHost`; 400 → `BadRequest`
  (`client.py:385-402`).
- A 204 returns `None`; a non-JSON 200 returns text (`client.py:384-391`).

**Cookie handling.** The oracle uses an `unsafe` aiohttp cookie jar so cookies set by an IP
host are accepted (`client.py:100-127`). `reqwest`'s shared jar has its own host policy, which
would make the behaviour depend on a third-party implementation. Design: a small explicit
cookie map in `session.rs`.

```rust
struct CookieMap(Vec<(String, String)>); // name, value; a later set replaces

fn absorb(&mut self, set_cookie_headers: &[&str]); // parse name=value before ';'
fn header(&self) -> Option<String>;                // "a=1; b=2"
```

This reproduces "accept the cookie, send it back" without depending on jar internals. It is
covered by a fixture test with a `Set-Cookie` on an IP literal.

### 4.4 Request id and cnonce

| Field | python-sagemcom-api | saltrouter-cli | Rust |
|---|---|---|---|
| `request_id` first value | 0 (starts at -1, pre-increments) `client.py:98,155-157,293` | 0 (starts at 0, post-increments) `sr_client.py:191-198` | `i64` starting at -1, pre-incremented; the first id is 0 in both modes |
| `request_id` wrap | Python int, no wrap | wraps to 1 at `UINT_MAX` `sr_client.py:193` | `saturating_add(1)` in API mode; saltrouter mode returns `1` when the next value would exceed `u32::MAX` |
| `cnonce` | `randrange(0, 500000)` = 0..=499999 `client.py:151-153` | `randint(0, UINT_MAX)` = 0..=4294967295 `sr_client.py:195` | `u64`, mode-dependent upper bound from `auth::nonce_upper` |
| `session-id` | int, 0 before login, -1 after logout `client.py:97,583` | int, 0 before login | `i32` |

The API crate defaults to the python-sagemcom-api ranges. `ClientConfig::saltrouter_compat`
switches exactly three behaviours: the `logIn` fields (`priority: false`, `persistent: "true"`),
the request-id wrap, and the cnonce range. The error model and the default retry policy are
unchanged.

This `i64` request id and the saltrouter wrap rule supersede the earlier `u32` sketch: the wire
value stays integral and API mode never wraps.

## 5. Serialization, models and parity tiers

### 5.1 Legacy key normalisation

The oracle applies `humps.decamelize` to every legacy response value before constructing a
model (`client.py:220-230`). Rust does **not** rely on serde aliases for 37 fields. Instead:

1. Parse the response into `serde_json::Value` (preserve order for output).
2. Walk the value and decamelize every object key to `snake_case` (the oracle's
   `humps.decamelize`, pinned by `docs/spikes/03-pyhumps.md`).
3. Deserialize the walked value into the model with plain snake_case field names. There is no
   `rename_all = "snake_case"`: the walker already produced the wire-side names, and
   `rename_all` cannot express the exceptions below.

The walker is a pure function with its own tests and a Kani harness (`models/kani.rs`,
`#[cfg(kani)]`). Only `SNMP` and `CLID` need an attribute — `#[serde(rename = "SNMP")] snmp` and
`#[serde(rename = "CLID")] clid` — because the walker leaves those keys unchanged and Rust needs a
snake_case field name. The walker turns `IPv4Addresses`, `IPv6Addresses` and `VendorClassIDv6` into
`i_pv4_addresses`, `i_pv6_addresses` and `vendor_class_i_dv6`, which match no field, so those three
`Device` fields stay unset — the same drop the oracle's `**kwargs` constructor performs (spike
§5.3).

REST payloads are **not** decamelized; each REST parser maps fields explicitly
(`client.py:743-752,805-819`), as the oracle does.

### 5.2 Models

| Model | Fields | Required | Source |
|---|---:|---|---|
| `Device` | 37 | none; derived `id` = uppercase MAC, `name` = `user_host_name` or `host_name` | `models.py:11-69` |
| `DeviceInfo` | 37 | none at the model; `mac_address` required only on the legacy fallback path | `models.py:74-127` |
| `PortMapping` | 19 | `uid`, `enable` | `models.py:132-167` |
| `SpeedTestResult` | 6 | all six; timestamp via the explicit-offset formatter (RD-3) | `models.py:171-190` |
| `WanStatus` | new | `status`; other fields optional | Shaped from `cli.py:522,880-905` |

Rules:

- Every optional model field is `Option<T>`. Missing stays missing; do not invent defaults.
- **Do not** use `deny_unknown_fields`. The oracle's `**kwargs` constructors silently drop
  unknown keys (`models.py:54,117,157`).
- The typed models reject a wrong-typed leaf (for example `"active": "true"` fails `Device`
  deserialization) where the oracle's dynamic `**kwargs` constructor stores the leaf verbatim
  (`models.py:54,117,157`). This deliberate divergence is recorded here and pinned by
  `device_wrong_typed_leaf_is_rejected`.
- `DeviceInfo.mac_address` is `Option<String>` in the model. The oracle's required-MAC guard runs
  after the aggregate read has already returned, so it fires only on the legacy per-leaf fallback;
  the REST `/api/v1/device` branch passes `mac_address` through and may return `None`
  (`client.py:743-793`). The typed read enforces the guard on the fallback path only.
- `SpeedTestResult.timestamp` is formatted by `format_timestamp(epoch, offset)` with an explicit UTC
  offset, never `time.localtime`: the oracle's output depends on the host TZ (RD-3).
- Derive `Debug` through `redact.rs`, which replaces password-like fields. Never derive a raw
  `Debug` on a type that holds the password.
- `WanStatus` carries: `status`, `ifname`, `last_change_secs`, `ipv4[]`, `ipv6[]`,
  `ipv6_prefixes[]`, `stats`. The leaf set is closed by `cli.py:892-916` and the live `IP_DATA`
  capture (`docs/captures/live-read-20261206T160458.txt:34`); an unknown leaf stays `None`.

  | `WanStatus` field | Wire leaf | Nested leaves |
  |---|---|---|
  | `status` | `Status` | — |
  | `ifname` | `IfcName` | — |
  | `last_change_secs` | `LastChange` | — |
  | `ipv4[]` | `IPv4Addresses` | `IPAddress`, `SubnetMask`, `IPGateway`, `Dns`, `AddressingType`, `Status` |
  | `ipv6[]` | `IPv6Addresses` | `IPAddress`, `Origin`, `IPAddressStatus` |
  | `ipv6_prefixes[]` | `IPv6Prefixes` | `Prefix`, `Origin`, `PrefixStatus` |
  | `stats` | `Stats` | `BytesSent`, `BytesReceived`, `ErrorsSent`, `ErrorsReceived`, `DiscardPacketsSent`, `DiscardPacketsReceived` |

### 5.3 Value ordering

Python dict order is the output contract (`source-inventory.md` B7). Enable
`serde_json/preserve_order` and keep values as `Value` until rendering. Do not sort keys.

### 5.4 Numbers

- Wire integers fit `i64`/`u64`; parse them as such.
- For raw CLI output, keep `serde_json::Number` so formatting is not coerced.
- Typed models use the narrowest type that is faithful; unknown numeric ranges stay `Value`.

### 5.5 Output escaping

The oracle is asymmetric:

- stdout `json`/`jsonl`/`pretty` use `ensure_ascii=False` (`output.py:95-118`); `human` output is
  plain UTF-8 text.
- stderr machine-format error JSON uses `json.dumps` defaults, so `ensure_ascii=True`
  (`output.py:141-142`); the default human error is plain UTF-8 `error: <message>`.

The Rust renderer uses `serde_json` for the JSON stdout formats (UTF-8) and an ASCII-escaping writer
for the machine stderr envelope. `human` output and human errors are plain UTF-8 text. This
asymmetry is part of parity for the machine formats; tests cover a non-ASCII message.

### 5.6 Byte-exact and semantic tiers

Byte-exact requires all three conditions:

1. Float formatting matches Python `json.dumps`.
2. Key ordering matches Python insertion order.
3. Escaping matches per stream (ASCII on stderr, UTF-8 on stdout).

| Surface | Tier | Note |
|---|---|---|
| `human` stdout | Semantic | Default format; per-command views, generic fallback, configured ANSI palette |
| Compact `-o json` stdout | Byte-exact when the three conditions hold | Machine format; not the default (`batch` keeps compact JSON as its default) |
| `jsonl` | Byte-exact under the same conditions | One row per line |
| stderr error JSON | Byte-exact | Machine formats only; `ensure_ascii=True` |
| Human error text | Semantic | Default format; `error: <message>` with indented extras, optional color |
| Exit codes | Exact | 0–8 |
| `system reboot --dry-run` preview | Byte-exact | RT06 literal; the only byte-compared write |
| Other write previews | Semantic | Compared as parsed JSON; `--show-secrets` reveals a redacted preview value (`RD-10`) |
| Legacy request envelope | Wire-exact | Compact JSON; asserted by tests |
| `pretty` | Semantic | Indentation is Python-specific |
| `tsv` | Semantic | Key union order; cell sanitising |
| `raw` | Semantic | String pass-through |
| REST payload mapping | Semantic | Field-by-field |

A failing byte-exact surface is downgraded to semantic with a recorded reason in `PARITY.md`,
never silently.

## 6. Authentication

Let `H` be MD5 or SHA512, lowercase hex.

| Method | Password hash | Credential | Auth key | Nonce |
|---|---|---|---|---|
| `MD5` | `md5(password)` | `md5(user:server_nonce:pass_hash)` | `md5(credential:request_id:cnonce:JSON:/cgi/json-req)` | 0..=499999 |
| `SHA512` | `sha512(password)` | `sha512(user:server_nonce:pass_hash)` | `sha512(credential:request_id:cnonce:JSON:/cgi/json-req)` | 0..=499999 |
| `MD5_NONCE` | `md5(password)` | `md5(md5(user::md5(password)):0:cnonce:JSON:/cgi/json-req)` | same value as the credential (the two are equal) | current cnonce, 0..=499999 |
| `NONE` | password | no hash | no hash | 0..=499999 |

Sources: `enums.py:10-13`; `client.py:151-197`; MD5_NONCE `client.py:159-170`.

Implementation notes:

- `EncryptionMethod` is a plain enum. Match with full paths to avoid `None` ambiguity.
- `MD5_NONCE` uses the **same** `_current_nonce` as the envelope cnonce. The `UINT_MAX` branch
  runs only if the nonce is `None` (`client.py:165`), which the Rust flow never does. The `0` in
  its auth-key input is a hard-coded field (`f = 0`, `client.py:159-170`), not the request id.
  Because `__generate_hash` ignores its input for this method, the credential and the auth key
  are the same string.
- `NONE` returns the input unchanged (`client.py:189`).
- The probe iterates MD5 → MD5_NONCE → SHA512 (the enum order minus NONE). It stops on
  `LoginRetryErrorException`, because more attempts extend a lockout (`client.py:594-640`).
  After a successful probe it resets the session to id 0, nonce "", request id -1
  (`client.py:616-621`).
- In REST mode the probe returns `NONE` (`client.py:601-602`).
- Password comparison is not a local secret comparison; no constant-time requirement. The
  password is still never logged.

Secret handling:

- The library takes `password: &str` on `login`, matching the oracle.
- The daemon holds `secrecy::SecretString` and calls `expose_secret()` only at the login call
  site.
- `Debug` for `ClientConfig` prints `password: <redacted>`.
- Error messages never include the auth key, cnonce, session id or password.

## 7. Session and API mode

```rust
pub struct Session {
    id: i32,            // 0 before login, -1 after logout
    nonce: String,      // legacy server nonce
    request_id: i64,    // -1 before the first request; resets to -1
    mode: ApiMode,      // the active mode
    cookies: CookieMap, // REST only
}

// Accessors: id(), nonce(), request_id(), mode(), cookies().
// Transitions: store_login(id, nonce), set_mode(mode), reset_after_logout(),
// reset_after_invalid_session(), accept_cookie(name, value).
```

The fields are private and the transitions are methods; the RE1 task sheet's "no public mutable
field" rule (`01-RE1-request-pipeline.md` RT23) wins over the earlier `pub` sketch.

- The client owns its session for its lifetime. The oracle's borrowed-session constructor
  (`client.py:75-102`) has no public equivalent, so ownership has no visible behaviour to port.
- `login()` with `ApiMode::REST` posts `/api/v1/login` and stores cookies.
- `login()` with `ApiMode::LEGACY` sends a `logIn` action and stores id and nonce
  (`client.py:324-364`).
- `ApiMode::AUTO` tries legacy, then falls back to REST only when the failure looks like a
  REST-only router: `UnsupportedHost`, or `Unknown`/`BadRequest` whose text contains
  "service unavailable" or `<html` (`client.py:544-554,555-570`).
- The fallback restores legacy state if REST also fails (`client.py:412-430`).
- `logout()` REST posts logout; legacy sends `logOut`; both clear the session
  (`client.py:575-590`).
- `XMO_INVALID_SESSION_ERR` resets id/nonce/request-id and raises `InvalidSession`. The auth
  retry layer then re-logs in.
- Methods that are legacy-only raise `NotImplemented` in REST mode (`client.py:587-592`).
  `ApiError::NotSupportedInRest` is the Rust equivalent; the legacy-only reads return it (RT32).

The daemon uses a private in-memory session and re-logins on `InvalidSession`. It never reads or
writes the CLI cache.

## 8. Retry policy

```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetryPolicy {
    Full,           // idempotent requests
    ConnectorOnly,  // non-idempotent requests: reboot, speed test
    None,           // single attempt, CLI parity
}
```

| Policy | Attempts | Retried errors | Oracle |
|---|---:|---|---|
| `Full` | 5 | connector, OS, server disconnected | `__post` (`client.py:232-239`) |
| `ConnectorOnly` | 5 | connector only | `__post_once` (`client.py:241-251`) |
| `None` | 1 | none | saltrouter `_post` (`sr_client.py:191-211`) |

- The backoff is exponential: 1 s, 2 s, 4 s, 8 s between the five attempts. The oracle uses
  `backoff.expo` with its default base and factor. No jitter is added; the client is a single
  process, so there is no herd to spread.
- A `ServerDisconnected` after a reboot request is **not** retried. The modem may have executed
  the action; retrying could reboot twice (`client.py:246-251`).
- `ConnectorOnly` retries only when the connection could not be opened. A timeout after send is
  treated as "unknown outcome" and returned to the caller.
- The loop takes `&dyn Clock`; `TokioClock` sleeps on the tokio timer in production and a paused
  clock in tests makes the attempt table instant. This clock is the only seam the retry test needs.
- Auth/session layer: on `Authentication`, `LoginRetryError`, `LoginTimeout` or
  `InvalidSession`, re-login once and retry the call (`client.py:653-663`, max two attempts).
  This layer wraps the transport policy, so a call can be: login → retry → re-login → retry.

Per-method mapping:

| Method | Transport policy |
|---|---|
| `get_value_by_xpath`, `get_values_by_xpaths`, `get_device_info`, `get_hosts`, `get_logs` | `Full` |
| `set_value_by_xpath`, `set_values_by_xpaths`, add/delete child | `Full` (the oracle treats them as repeatable) |
| `reboot`, `run_speed_test` | `ConnectorOnly` |
| CLI saltrouter-compatible requests | `None` |
| `get_logs` second GET to `log_uri` | `None` (`client.py:866-880`) |

`get_logs` makes a second, unauthenticated, non-retried GET (`client.py:866-880`). It uses a
separate request with no envelope and no session.

## 9. Action primitive

The CLI needs raw get/set/add/delete/RPC with partial results. One primitive, policy flags,
no per-method wrappers.

```rust
pub enum Action {
    GetValue { xpath: String, options: Option<Value> },
    SetValue { xpath: String, value: Value, options: Option<Value> },
    AddChild { xpath: String, value: Value, uid: Option<i64> },
    DeleteChild { xpath: String },
    Rpc { method: String, xpath: Option<String>, parameters: Option<Value> },
    Login { user: String, saltrouter: bool },
    Logout,
}

pub struct ActionOutcome {
    pub method: String,
    pub xpath: Option<String>,
    pub ok: bool,
    pub value: Option<Value>,       // getValue
    pub parameters: Option<Value>,  // writes and RPC
    pub capability: Option<Value>,  // getValue
    pub error: Option<WireError>,
}

pub struct WireError {
    pub code: Option<i64>,
    pub description: Option<String>,
}
```

A pre-send `Action` serializes without an `id`; the envelope assigns `0..n` at send. The
saltrouter-compatible path sends xpaths verbatim and omits `options` unless the caller supplies it;
the typed legacy path keeps its percent-encoding and `options: {}`.

Behaviour:

- One request may carry several actions; results are positional.
- A request-level error aborts the batch; an action-level error sets `ok = false` for that
  action and leaves the others (`sr_client.py:245-283`).
- `getValue` unwraps the single-key `{Leaf: value}` shape; a multi-node predicate returns a
  list (`sr_client.py:285-294`).
- The raw primitive never rewrites caller parameters. `rpc("reboot")` forces
  `{"source": "GUI"}` only in the CLI command (`sr_client.py:329-330`); the typed library
  reboot path is `Client::reboot()`, which is sent once (`ConnectorOnly`).
- `--dry-run` serialises the actions without sending them.
- The batch uses one transport attempt (`RetryPolicy::None`), matching the oracle's `httpx`
  call; only the typed read paths use the retry matrix.
- saltrouter compatibility mode adds `"persistent": "true"` and the session options to
  `logIn` (`sr_client.py:50-60,213-234`), uses the numeric error model, and lets the primitive
  auto-login and re-login once on a session error after a full session reset
  (`sr_client.py:245-272`).

The typed API methods use the same primitive for legacy; REST typed methods bypass it. This is
the seam the plan calls out: typed API for parity, primitive for the CLI escape hatch.

## 10. Daemon design

### 10.1 The one configuration schema

`sagemcom-config` owns the schema; the CLI and the daemon both link it, so a key cannot mean
two things. The file is strict: an unknown section or key is rejected, `schema_version` must be
`1`, and every key must be present except the optional output-color settings (`output.color`, the
`[output.colors]` table, and any individual `output.colors.<item>`), which fall back to the schema
defaults when absent. `Config::default()` supplies the template and the migration base; for every
other key the loader never substitutes a default for a missing key.

Path resolution is identical in both binaries: `--config`, then
`$XDG_CONFIG_HOME/sagemcom/config.toml`, then `$HOME/.config/sagemcom/config.toml`.

| Section.key | Type | Template value | Validation |
|---|---|---|---|
| `schema_version` | int | `1` | must equal `1` |
| `modem.host` | string | `""` (required) | non-empty |
| `modem.port` | int | `80` | 1..=65535 |
| `modem.user` | string | `""` (required) | non-empty |
| `modem.password` | string | `""` (required) | non-empty; redacted in every view |
| `modem.protocol` | string | `"auto"` | `legacy`, `rest` or `auto` |
| `connection.timeout_secs` | float | `30.0` | finite and > 0 |
| `connection.min_request_interval_ms` | int | `500` | 0..=86400000; `0` disables the API request pacing |
| `connection.ca_cert` | string | `""` | empty, or a PEM path the CLI loads as an extra trust anchor |
| `connection.verify_tls` | bool | `true` | — |
| `connection.saltrouter_compat` | bool | `false` | — |
| `output.format` | string | `"human"` | `human`, `json`, `pretty`, `jsonl`, `tsv` or `raw` |
| `output.color` | string | `"auto"` | `auto`, `always` or `never`; optional in the file, defaults to `auto` when absent |
| `output.colors.<item>` | string | role default (table below) | one accepted ANSI color name; optional table and optional items each default to the role default |
| `daemon.interval_secs` | int | `60` | 1..=86400 |
| `daemon.probe_timeout_secs` | int | `5` | > 0 |
| `daemon.failure_threshold` | int | `5` | > 0 |
| `daemon.reboot_cooldown_secs` | int | `1800` | >= 0 |
| `daemon.max_reboots_per_run` | int | `12` | > 0 |
| `daemon.stuck_modem_cooldown_secs` | int | `21600` | 0..=2592000 (30 days); `0` disables the stuck quarantine |
| `daemon.scheduled_reboot_secs` | int | `0` | 0..=2592000 (30 days); `0` disables the timer |
| `daemon.scheduled_reboot_weekday` | string | `""` | empty, or `mon`..`sun` or a full English weekday name (case-insensitive); set together with `daemon.scheduled_reboot_time`, and the pair requires `daemon.scheduled_reboot_secs = 0` |
| `daemon.scheduled_reboot_time` | string | `""` | empty, or strict `HH:MM` 24-hour time in `00:00`..=`23:59`; set together with `daemon.scheduled_reboot_weekday` |
| `daemon.schedule_timezone` | string | `"system"` | `system`, or a time zone that `jiff` knows |
| `daemon.interface` | string | `"auto"` | `"auto"` or an existing interface |
| `daemon.require_local_network_grant` | bool | `true` | — |
| `probes.sites` | array | see below | 1 to 16 absolute `http`/`https` URLs with a host, each at most 2048 characters |
| `control.socket_path` | string | `""` (platform default) | empty, or a path whose parent does not let group or other users write it |
| `logging.file` | string | `""` (platform default) | empty, or a path; an unopenable path only warns at startup |
| `logging.filter` | string | `"info"` | non-empty `tracing` filter |
| `logging.max_bytes` | int | `10485760` | > 0 |
| `logging.max_files` | int | `5` | 1..=100 |

The table lists 43 keys: 42 dotted keys (the `output.colors.<item>` row expands to the twelve color
keys below) plus `schema_version`. The two weekly keys form one pair:
both empty disable the weekly timer; a set pair is mutually exclusive with a non-zero
`daemon.scheduled_reboot_secs` (§10.3). The `daemon.schedule_timezone` value is schema-checked and
returned by `GET /v1/config`, but the weekly timer resolves the next occurrence in the system time
zone.

**Output colors.** The twelve `[output.colors]` roles accept the lowercase ANSI names `default`,
`black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, `brightred`, `brightgreen`,
`brightyellow`, `brightblue`, `brightmagenta`, `brightcyan`, `brightwhite`, `grey` and
`brightblack`. `grey` is ANSI bright black (SGR 90) and `brightblack` is its alias; `default` emits
no escape code. A missing `output.color`, a missing `[output.colors]` table, or any missing
individual color item falls back to the schema default in the table below, so an older file without
the color keys still loads; `output.format` remains required.

| `output.colors.<item>` | Default | Meaning |
|---|---|---|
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

Default sites:

```toml
probes.sites = [
  "https://www.google.com/generate_204",
  "https://cloudflare.com/cdn-cgi/trace",
  "https://example.com",
]
```

**Required keys.** `modem.host`, `modem.user` and `modem.password` ship empty. A run that finds
one empty exits 8 and names the key and the fix:

```
required key `modem.host` is empty; run `sagemcom config set modem.host <value>`
```

The password message asks for `--stdin` instead of `<value>`. `config list` and `config get` still
read such a file, because they parse without validating; every other command validates first.

**Mode.** The loader rejects a file that a group or other user can access
(`mode & 0o077 != 0`) with a `chmod 600` message. `config init` and `config set` write the file
atomically at 0600 and create a missing parent at 0700. `config doctor` requires exactly 0600 and
a private parent, and reports a looser mode as a configuration problem.

**The five startup failures.** A missing file, a loose mode, a parse failure (unknown section or
key, wrong type, absent key, unsupported `schema_version`), a validation failure, or an unusable
socket path all exit 8. Each message names the file, the dotted key and the command that fixes it.
`config doctor` reports the same checks without failing on the first one.

The default socket path is `~/Library/Application Support/sagemcom/daemon.sock` on macOS and
`$XDG_RUNTIME_DIR/sagemcom-daemon.sock` on Linux. When Linux has no `XDG_RUNTIME_DIR`, the default
falls back to `$HOME/.local/state/sagemcom/daemon.sock`, whose parent the daemon creates 0700, so
the default passes the socket validation. An empty `control.socket_path` with no resolvable home
is an error, not a guess.

`sagemcom config migrate` reads the old `cli.toml` and `daemon.toml` as loose tables and reports
`carried`, `dropped` and `added` keys; a password comes only from `--import-env-file`, never from
an environment variable. The daemon itself never writes the file.

### 10.2 Ladder cycle

![Daemon ladder](architecture/fig-05-daemon-ladder.png)

```
on tick (polled only between cycles; a missed tick is coalesced, not queued):
  link = local_link(interface)
  if link is down:
      state.record_skip(); return
  if not tcp_reachable(host, port, probe_timeout):
      policy.record_failure(); maybe_reboot(); return
  wan = client.get_wan_status()          // 15 s API timeout
      Up | Down | Unknown
  sites_ok = any(site_probe_ok(site, probe_timeout) for site in sites)
  if wan == Down or not sites_ok:
      policy.record_failure(); maybe_reboot()
  else:
      policy.record_success()
```

Rules that must not drift:

1. A link-down cycle changes nothing in the ladder. It is not a success and not a failure; the
   periodic timer (§10.3), when due, still fires.
2. At most one failure per cycle, even if WAN and sites both fail.
3. A modem TCP failure short-circuits steps 3 and 4.
4. WAN `Unknown` (unknown path or unsupported firmware) does not count by itself. The site
   step still runs; a failure there counts.
5. A WAN transport error counts as failure, consistent with step 2.
6. A successful cycle resets the counter to 0.
7. Reboot resets the counter to 0 and starts the cooldown.
8. During cooldown, failures are logged but not counted; cooldown does not extend.
9. The rolling 24 h cap is checked before every reboot, including a manual one.
10. A probe that cannot run — a local-link enumeration error, a site HTTP-client build failure, or
    every site probe task dying (`ProbeError`) — is logged and counts nothing. It is neither a
    success nor a failure, so a host-side problem can never reach the reboot threshold.

**Pacing** is library-wide and sits below the ladder: every modem API request — the legacy and
REST calls, the log-download `GET`, and each retry attempt — passes through `RateLimited`, a
transport wrapper in `sagemcom-api`. It spaces each request at least `min_request_interval` after
the previous admission, so neither the CLI nor the daemon can bypass it.
`ClientConfig::min_request_interval` defaults to 500 ms and `Duration::ZERO` disables the pacing.
Both binaries map `connection.min_request_interval_ms` to that field (§10.1); the CLI has no
separate pacing flag. The limit covers the ladder's WAN call and every reboot, re-login and
log-download request alike.

**As built (RE11).** Step 3 maps `WanStatus.status` with `ladder::outcome_from_status`: `trim()` and
an ASCII-case-insensitive comparison against `"up"` and `"down"`; anything else is `Unknown`. A
REST-only firmware answers `NotSupportedInRest`, and a firmware without the WAN path answers
`UnknownPath`; both map to `Unknown` (rule 4), not to a transport failure. A session trigger (auth,
lockout, login timeout or an expired session) from the WAN call ends the cycle with a re-login and
no policy count (`DESIGN.md` §10.6). The loop awaits
each cycle inline and polls the tick only between cycles with `MissedTickBehavior::Delay`, so a
cycle never overlaps and a missed tick is coalesced; `POST /v1/check` adds the shared lock in RE12
(§3.4).

### 10.3 Policy

```rust
pub struct Policy {
    consecutive_failures: u32,
    cooldown_until: Option<Instant>,
    reboot_times: VecDeque<Instant>, // pruned to 24 h
}

pub enum Decision { None, Reboot, SkipCooldown, SkipCap }

pub fn decide(now: Instant, state: &Policy, cfg: &PolicyConfig) -> Decision;
```

`decide` is pure and takes `Instant` values supplied by the caller. The Kani harness uses the
same arithmetic over `u64` seconds, so the proof does not need a clock.

- Threshold: `consecutive_failures >= failure_threshold`.
- Cooldown: `now < cooldown_until` → no reboot.
- Cap: count entries with `now.saturating_duration_since(t) < 24 h`; if `>= max_reboots_per_run`
  → no reboot.
- On reboot: push `now`, set counter 0, set cooldown.
- On success: set counter 0. Do not clear the cooldown; it protects the modem even if a probe
  succeeds early.
- A manual reboot (`Policy::request_manual`) bypasses the threshold and the cooldown, but it is
  recorded in the same window and refused at the cap. `decide` checks the cap before the cooldown,
  so a policy state that is both cooling and at the cap reports `SkipCap`.
- A failure recorded during the cooldown is logged and leaves the counter unchanged; the cooldown
  deadline is never extended.

The periodic timer (`daemon.scheduled_reboot_secs` = `N`, `0` disables it) reboots the modem on its
own schedule, independent of the ladder and the failure threshold. It is evaluated at the end of
each scheduled check cycle, so a due deadline is only observed on the first cycle at or after it:
with `interval_secs` > N the reboot happens on that next cycle, i.e. every `max(interval_secs, N)`
seconds (rounded up to the next cycle when `N` is not a multiple of `interval_secs`). The first
scheduled cycle arms the timer `N` seconds ahead, so it never fires at startup; a later cycle fires
once when the deadline is due and then moves the deadline forward by `N`. The timer is independent
of the ladder: it still fires after a link-down cycle or a cycle that aborted on a modem or WAN
failure, because those paths only affect the failure counter. A cycle that needs re-login is the
exception: it skips the timer and leaves the deadline in place, so the next healthy cycle fires it.
A live reload (`sagemcom config set` → `POST /v1/reload`) that changes the key re-arms the timer
one interval from the next cycle. A scheduled reboot bypasses the threshold and the cooldown like
a manual one, but it is recorded in the same rolling window and is still bounded by the 24 h cap;
a cap refusal is logged and not retried. A scheduled cycle that already rebooted at the threshold only advances the timer, so one
cycle never reboots twice. The status `last_reboot.reason` literal for a timer reboot is
`scheduled`.

The weekly timer is the local-time alternative to the periodic one. It is armed only when both
`daemon.scheduled_reboot_weekday` and `daemon.scheduled_reboot_time` are set: the weekday is
`mon`..`sun` or a full English name (case-insensitive) and the time is strict `HH:MM` 24-hour, from
`00:00` to `23:59`. Both keys empty disable the timer; exactly one key set is a validation error, so
an operator cannot arm half a schedule; and a set pair is an error when
`daemon.scheduled_reboot_secs > 0`, because two schedules would be ambiguous. The deadline is the
next occurrence of that **local** weekday and time after the daemon starts, using the system time
zone through the pinned `jiff` crate; it is never "now", so the daemon never reboots at startup.
`jiff`'s `compatible` disambiguation resolves a daylight-saving gap forward (for example `02:30` on
a spring-forward day becomes `03:30` at the new offset) and a repeated fall-back hour at its first
occurrence. Only scheduled check cycles evaluate the timer: a manual `POST /v1/check` cycle never
fires it, and a cycle that needs re-login skips it and leaves the deadline in place. A live
reload that changes either key clears the armed slot, so the next scheduled cycle re-arms it
at the next occurrence. Like the
periodic timer, a weekly reboot bypasses the threshold and the cooldown, is recorded in the same
rolling window, consumes the same `max_reboots_per_run` cap (a refusal is logged and not retried),
and reports `last_reboot.reason = "scheduled"`; the log line names the reason `weekly`.

The cap is **in-memory**: `reboot_times` is a `VecDeque` that is empty when the daemon process
starts, so `max_reboots_per_run` bounds reboots **per daemon run**, not across a restart.
There is no absolute "no more than 12 per rolling 24 h" guarantee once the daemon restarts; every
restart begins a fresh window (and `reboots_last_24h` likewise counts only since process start).

A cycle can take up to 5 + 15 + 5 = 25 s. If `interval_secs` is below 30, log a warning at
startup; cycles never overlap regardless.

### 10.4 Local link

`if-addrs` — the `getifaddrs` binding, exact-pinned `=0.16.0` and `cargo deny`-clean — is the
interface source. `InterfaceFlags::UP` is admin-up, not carrier (plan research). The predicate is:

```
!LOOPBACK && UP && (has IPv4 not in 169.254.0.0/16 || has IPv6 not in fe80::/10)
```

`"auto"` picks the first matching interface by name for determinism. An explicit name must
exist and satisfy the same predicate; otherwise the cycle is a link-down skip. Strict carrier
detection would need `/sys/class/net/<if>/carrier` or macOS `SCNetworkReachability`; it is not
required, because a missing non-link-local address is the condition that matters for routing.

### 10.5 Probes

| Step | Implementation | Success |
|---|---|---|
| 2 Modem | `TcpStream::connect` wrapped in `tokio::time::timeout` | connection established |
| 4 Sites | `reqwest::Client::get` on the shared probe client, one per site, concurrently | HTTP status < 400 |

Site success is "a response arrived and it was not a server error". This tests reachability,
not content. A captive portal that returns 200 passes the site step; the WAN step usually
catches the underlying fault. Recorded as a design decision.

### 10.6 Startup and auth

1. Refuse an agent context: `AGENT=1` without `SAGEMCOM_ALLOW_AGENT=1` exits 1.
2. Load the one `config.toml`, parse and validate it, and take the password. A missing file, a
   loose mode, an unknown key, an unsupported `schema_version` or an empty required key exits 8
   and names the key and the fix.
3. Install the log subscriber from `[logging]`: `filter` (default `info`) and the tee/rotation
   sink selected by `file`, `max_bytes` and `max_files` (§10.9).
4. Check the macOS Local Network grant (§10.8). A missing, malformed, foreign or moved record
   exits 8, and so does a source build with no app bundle. Linux, or
   `daemon.require_local_network_grant = false`, skips the check.
5. Probe `modem.host:modem.port` once and log the result. A failure is a warning, never a stop: a
   powered-off modem, a wrong host and a missing permission look identical at the socket layer.
6. Build the transport (a build failure exits 5), then `login()` once. `Authentication` (or an
   already-invalid session) → exit 3. Every other failure — `Network` (`Connection`, `Timeout`,
   `LoginTimeout`, `Tls`) or `Unreachable` (a lockout (`LoginRetry`), a protocol error, an
   otherwise unusable modem) — leaves the daemon running without a session; each cycle retries
   the login under the pacing rule (§10.2).
7. Prepare the socket directory, bind the control socket (a bind failure exits 2), install signal
   handlers, run the loop.

**Local Network privacy (macOS).** macOS gates every connection to the local subnet behind the
Local Network privacy permission. It is not specific to the daemon: any local-subnet client is
subject to it. An interactive `sagemcom` inherits the grant of the terminal it runs in, so it works
in a shell the operator has already approved; a `cron` job or a bare, non-bundled `launchd` agent
runs without that grant and is silently denied. Automation therefore goes through the daemon, which
holds its own grant against its bundle identity (§10.8).

**As built:** `install`, `authorize`, `start` and `uninstall` are the synchronous subcommands,
dispatched by `cli::run`. The hidden `--authorize-local-network` mode builds the runtime before the
log subscriber and runs `authorize::run`. With no subcommand the default command builds the
multi-thread runtime, then runs the prelude (agent gate, config, validation, grant, startup probe),
builds the client and logs in. Exit codes: 1 for the agent refusal, 2 for invalid usage or a
socket that cannot be bound, 3 for an auth rejection, 5 for a transport that cannot be built, 8 for
a configuration or grant failure, 0 on a clean shutdown.

Mid-run auth error: the client already performs its own one-shot re-login for a session trigger, so
a trigger that surfaces to the loop means that attempt failed. The loop performs **one** `login()`
and counts it; the client-internal attempt is invisible. The daemon's own classification is
`client.rs::classify_login_error`:

- `Authentication` and `InvalidSession` are `Auth`. Three consecutive **auth** re-login failures
  exit 3 — a rotation cannot reboot forever.
- `Connection`, `Timeout`, `LoginTimeout` and `Tls` are `Network`: a transient failure that is
  logged, retried on the next cycle, and counts one stuck API failure (below).
- `LoginRetry` (a lockout) and every other failure — `Unauthorized`, a protocol error, an
  unsupported host or REST path — are `Unreachable`: non-fatal and logged as the transient
  re-login failure, but not counted, because the modem is answering and this is not the hung-API
  state.

A successful re-login resets the auth count and the stuck API failure counter; a cycle that ends in
a re-login records no policy failure, so the policy counter is unchanged.

**Stuck modem.** The modem is *stuck* when its TCP port still answers (the probe in step 2
succeeds) but the API call that follows fails with a `Network` class — exactly `Connection`,
`Timeout`, `LoginTimeout` or `Tls`. A lockout (`LoginRetry`) is not part of that set: it is
`Unreachable`, logged, and feeds no counter, because the modem is answering. After
`daemon.failure_threshold` consecutive such failures the daemon logs that the API is stuck and
sends **no** reboot attempt — the reboot RPC uses the same hung endpoint — and defers both reboot
timers. It then makes no further connection for
`daemon.stuck_modem_cooldown_secs` (default `21600`, six hours). The modem needs a power cycle. `0`
disables the quarantine and keeps the pre-existing failure/reboot ladder. When the cooldown
expires the daemon moves both timers forward, logs the resumption and makes exactly one attempt; a
failure re-quarantines the modem for another full cooldown. A manual `POST /v1/check` records the
policy failure but counts no API failure and never quarantines. The stuck deadline lives in
memory, so a daemon restart clears it.

### 10.7 Shutdown

- SIGTERM/SIGINT: stop the timer, cancel the in-flight probe, `logout()` with a 2 s cap, unlink
  the socket, flush, exit 0. Internal deadline 8 s; systemd `TimeoutStopSec=10`.
- A second SIGTERM/SIGINT while the logout is in flight skips the remaining wait and exits 0.
- `POST /v1/stop`: respond 200, then the same path (RE12).
- A stale socket is unlinked before bind. If bind fails because another daemon holds it, exit
  with a clear message; do not unlink a live socket.
- **As built (RE11):** there is no socket yet, so shutdown is cancel → `logout` (2 s cap) → 8 s
  internal deadline → exit 0. The release profile keeps `panic = "abort"`: the loop never depends
  on a `JoinError`, and a panic is fatal so the supervisor restarts a whole process rather than
  leaving a half-dead task holding the cycle lock.

### 10.8 Service subcommands

`sagemcom-daemon` has four operator subcommands, independent of the control plane:

| Command | Effect |
|---|---|
| `install` | Render the platform template (LaunchAgent plist or systemd unit), write it, print the enable command, and on macOS print the `authorize` line before it |
| `authorize` | macOS: launch the installed app bundle once (`open -W`), which raises the Local Network prompt, then accept only a grant record written by that launch. Linux: print that no grant is needed and exit 0 |
| `start` | Start the installed service: `launchctl bootstrap` (or `kickstart -k` when the label is already loaded) on macOS, `systemctl --user daemon-reload` then `systemctl --user start sagemcom-daemon` on Linux |
| `uninstall` | Stop the service and remove the unit/plist; leave the config and logs in place |

**Configuration is the CLI's job.** `sagemcom config init` writes the file and
`sagemcom config set` fills the three required keys; `sagemcom-daemon` never creates or writes it.
The macOS pkg cannot do that step for the operator: its scripts run as root, `config init` refuses
to run as root, and root is exempt from the Local Network privacy check, so a record it wrote would
say nothing about the operator's own permission. The supported sequence is therefore:

```
sagemcom config init
sagemcom config set modem.host <host>
sagemcom config set modem.user <user>
sagemcom config set modem.password --stdin
sagemcom-daemon install
sagemcom-daemon authorize
sagemcom-daemon start
```

`install` never starts the service silently; it prints the exact `launchctl`/`systemctl`
command. `start` is the explicit second step: it refuses when the service file is absent (exit 2,
naming `sagemcom-daemon install`), and on Linux it adds the `loginctl enable-linger <user>` hint to a
failed start. On macOS, `start` bootstraps the `gui/<uid>` domain with the plist path
(`launchctl bootstrap gui/<uid> <plist>`); passing a service target instead makes `launchctl` exit
64. On Linux `start` runs `systemctl --user start` and does **not** enable the unit at
login; `install` prints the `enable --now` form for that. This keeps the operator in control and
makes the install auditable. On macOS the sequence is `config init` → `config set` → `install` →
`authorize` → `start`; on Linux it is `config init` → `config set` → `install` → `start`.

**macOS bundle and Local Network.** A Local Network decision is recorded against a bundle
identifier. A bare LaunchAgent binary has none, so `nehelper` cannot attribute it and macOS silently
denies every connect to the modem's subnet: every cycle logs `the modem does not answer` while
`ping` and `curl` from a shell succeed. The package therefore installs a signed app bundle at
`/usr/local/libexec/sagemcom/sagemcom-daemon.app` — identifier `ca.buckaway.sagemcom-daemon`,
`LSUIElement`, `NSLocalNetworkUsageDescription` — and the LaunchAgent runs its executable. `install`
resolves `$SAGEMCOM_DAEMON_BINARY` first, then the bundle when it sits beside the running binary,
then the running binary itself, so a source build still renders a working job. The bare
`/usr/local/bin/sagemcom-daemon` stays for the operator commands.

`authorize` runs `open -W <bundle> --args --authorize-local-network --config <path>` through the
same runner as `start` and `uninstall`. The hidden mode starts no service and installs no logging: it
makes one TCP probe to `modem.host:modem.port`, retries every 2 s for up to 90 s, and writes
`<socket dir>/local-network-grant` (0600) on the first success. The record is
`v1 <epoch> <bundle-id> <bundle-path>`; `authorize` accepts it only when this launch wrote it and it
is at most 120 s old, so an older record can never pass. A denial prints the manual path — System
Settings → Privacy & Security → Local Network.

The record is the daemon's **startup gate**, not a diagnostic (§10.6): on macOS with
`daemon.require_local_network_grant = true`, the daemon reads it, requires the expected bundle
identifier and the running bundle path, and exits 8 when either differs. That proves `authorize`
ran on this machine. It cannot prove that the permission is currently active: Apple exposes no API
for that, so a revoked permission still shows up as an unanswered probe and a logged warning.

### 10.9 Logging

`tracing_subscriber` writes one process log through `logging::LogSink`. The sink **tees** every event
to stdout (so a foreground run still prints it on the terminal) and, when a file is selected, appends
the same event to a size-based rotating file. The launchd plist keeps `StandardErrorPath` for stderr
but sets no `StandardOutPath`.

Path resolution, highest priority first:

1. `logging.file`, when non-empty.
2. Platform default: macOS `~/Library/Logs/sagemcom-daemon.log`; Linux **none**, because journald
   owns the log.

The filter comes from `logging.filter` (default `info`); `RUST_LOG` is not read, so one file holds
the whole logging configuration. The file is created and kept mode `0600`. Rotation keeps
`logging.max_files` files — the current log plus its rotations — at `logging.max_bytes` each, so the
defaults bound the log at about 50 MiB (5 files of 10 MiB). An existing file is appended to and its
length counts toward the next rotation. An unopenable path writes one warning to stderr and leaves a
stdout-only sink; a bad log path never stops the daemon.

The event list is stable enough for an operator to follow a run without debug output:

| Event | Level | Fields |
|---|---|---|
| Startup | `info` | host, user, interval, failure threshold, cooldown, `max_reboots_per_run`, scheduled interval, `scheduled_reboot_weekday`/`scheduled_reboot_time`, log file, socket path |
| Startup continues without a session | `warn` | failure class; `the daemon continues without a session; each cycle retries the login` |
| One line per cycle | `info` | `ok`, per-step `link`/`modem`/`wan`/`sites`, outcome (`success`/`failure`/`skip`), consecutive failures, `reboots_last_24h`, cooldown, origin (`scheduled`/`manual`) |
| Reboot, before | `info`/`warn` | reason (`threshold`/`manual`/`scheduled`/`weekly`), reboot count |
| Reboot, after | `info` | reason and outcome (`ok`/`accepted`/`failed`) |
| Suppressed reboot | `info`/`warn` | cooldown or cap, with the limit |
| Control actions | `info` | check-now request/refusal/completion, changed config fields, stop request, manual reboot refusal and outcome |
| Re-login | `info`/`warn` | request, success, failure count |
| Re-login, transient failure | `warn` | failure class (`Network`/`Unreachable`); `the re-login failed; the daemon keeps running` |
| Stuck declaration | `warn` | `failures`, `threshold`, `stuck_secs`, `resume_after`; `the modem API is stuck; it needs a power cycle; no connection attempt for the configured cooldown` |
| Stuck resumption | `info` | `the stuck cooldown ended; resuming the checks` |
| Shutdown | `info` | reason (`shutdown`/`failure`/`usage`/`relogin_limit`/`network`) and uptime |

The API pacing wait is silent at `info`; it is at most a `debug`-level detail.

The log never carries the password, the auth key, a cnonce, a session id, or a cookie value
(§14). Linux operators read the same events with `journalctl --user -u sagemcom-daemon`.

## 11. Control plane

![Control flow](architecture/fig-07-control-plane.png)

### 11.1 Transport and lifecycle

- `tokio::net::UnixListener` at `control.socket_path`.
- Parent directory validated: it must be 0700 and owned by the daemon's uid (anchored to `$HOME`'s
  owner, the std-only check); created 0700 if missing. A group/other-accessible or foreign-owned
  parent is rejected with exit 2 before bind.
- A stale socket is detected with a 1 s `UnixStream::connect` probe: connected → the socket is live
  and the daemon refuses; `ConnectionRefused` → stale, unlink; `NotFound` → absent; any other error
  → refuse without unlinking. A non-socket path is never unlinked. Bind then `chmod 0600`; a bind
  race reports "occupied (possibly a second daemon)". Clean shutdown unlinks only when
  `symlink_metadata` still matches the `(dev, ino)` captured at bind.
- `axum` 0.8.9 serves the router directly over the `UnixListener` (its `Listener` impl is
  `cfg(unix)`); graceful shutdown observes the shutdown `watch` and the drain is capped at 2 s.
- Peer check: the socket mode is the boundary; the daemon also compares `UCred::uid()` from the
  accepted connection with the socket owner's uid. Mismatch (or an unreadable credential) → 403.
- No TCP listener, no token, no TLS. All traffic is local JSON.
- No unbindable path: the `sun_path` ceiling is 103 bytes on macOS and 107 on Linux, and an
  over-long configured path is rejected with a clear error.

### 11.2 Endpoints

| Method | Path | Request | Success | Errors |
|---|---|---|---|---|
| GET | `/v1/status` | — | 200 status | 500 |
| GET | `/v1/config` | — | 200 effective config, password redacted | 500 |
| POST | `/v1/reload` | — (body ignored) | 200 `{"config":…,"restart_required":[…]}` | 400 (the file does not load), 500 |
| POST | `/v1/check` | — | 200 check result (`ok` true or false) | 409 (cycle busy or stuck), 502 (modem abort), 500 |
| POST | `/v1/reboot` | `{"confirm": true}` | 202 accepted | 400, 409 (busy, stuck or cap), 502 |
| POST | `/v1/stop` | — | 200, then exit | 500 |

Every endpoint is additionally 403 when the peer uid does not match the socket owner.

Error body, matching the CLI envelope shape (`output.py:141-142`):

```json
{"error":{"type":"validation","message":"invalid configuration /Users/me/.config/sagemcom/config.toml: `daemon.interval_secs` must be 1..=86400; found 0; run `sagemcom config set daemon.interval_secs <value>`"}}
```

A `POST /v1/reboot` body error still names the JSON path in `field`; a reload error names the file
and the dotted key inside `message` and leaves `field` absent.

The daemon's `type` vocabulary is `validation | busy | cap | stuck | modem | internal` (plus
`forbidden` for the peer check); it is not the CLI's set, only the envelope shape is shared.
Messages are ASCII-only: non-ASCII scalars are escaped as lowercase `\uXXXX` (surrogate pairs above
the BMP).

While the modem is quarantined as stuck (§10.6), `POST /v1/check` and `POST /v1/reboot` fail with a
409 `stuck` before any modem I/O; the message is `the modem API is stuck; power-cycle it or wait for
the stuck cooldown`, and both log `outcome=refused reason=stuck`. `GET /v1/status`, `GET
/v1/config`, `POST /v1/reload` and `POST /v1/stop` stay available. With
`daemon.stuck_modem_cooldown_secs = 0` the refusal never occurs.

Status response:

```json
{
  "uptime_secs": 1234,
  "last_check": {"at":"2026-12-05T12:00:00Z","ok":true,"steps":{"link":"up","modem":"ok","wan":"up","sites":"ok"}},
  "consecutive_failures": 0,
  "last_reboot": {"at":"2026-12-05T11:00:00Z","reason":"threshold"},
  "reboots_last_24h": 1,
  "cooldown_remaining_secs": 0,
  "wan_state": "up",
  "version": "0.1.0"
}
```

`last_check` and `last_reboot` are `null` before the first cycle / first reboot. Timestamps are UTC
RFC 3339 from a pure `std::time` helper (Howard Hinnant's days-to-civil algorithm, clamped to
1970-01-01T00:00:00Z .. 9999-12-31T23:59:59Z); that **status formatter** uses no `chrono` and no
`time`. Local-time scheduling is the separate case: the weekly timer (§10.3) uses the pinned `jiff`
crate for the system time zone and its daylight-saving rules. `last_reboot.reason` is
`threshold`, `manual` or `scheduled`, derived at the call site.

The step literals are fixed: `link` is `up|down`; `modem` is `ok|failed`; `wan` is
`up|down|unknown|failed`; `sites` is `ok|failed|skipped`. `skipped` marks a step that did not run
because an earlier step ended the cycle, and `wan: unknown` covers an unknown path or a REST-only
firmware.

`POST /v1/check` runs one cycle synchronously and returns the check result (same shape as
`last_check`). A completed cycle always returns 200, with `ok:false` when the ladder decided
failure; 502 is reserved for a cycle that could not complete (the modem TCP probe failed, the WAN
call hit a transport error, or a session error needs a re-login).

A control-initiated check records a failure and can move the counter to the threshold, but it never
actuates a reboot: the actuator is reserved for the scheduled loop, so a stray `curl POST /v1/check`
cannot reboot the modem. The next scheduled cycle makes the decision with the recorded counter.

`POST /v1/reload` ignores its body and re-reads `config.toml` from the path the daemon started
with. The file is the only writer path, so the endpoint carries no partial document:

- The read, parse and validation run on the blocking pool while the config lock is held. The live
  configuration changes only after the new file loads, so a rejected reload leaves the running
  daemon untouched and answers 400 `validation` with the same key-and-fix message a CLI run prints.
- The response is `{"config":{…},"restart_required":[…]}`. `restart_required` names the dotted keys
  that were built at startup and need a daemon restart: `modem.*`, `connection.*`,
  `control.socket_path` and `logging.*`. The daemon builds its transport once from the library
  defaults, so `connection.timeout_secs`, `connection.ca_cert` and `connection.verify_tls` change
  CLI behaviour only; they still appear in the list because they are startup state.
- Every other change applies live: the loop takes a configuration snapshot at the start of each
  cycle, so `daemon.*` and `probes.sites` take effect on the next cycle.
- `sagemcom config set` performs the reload for the operator: it saves the file atomically, posts
  here, and prints `restart the daemon to apply: <keys>` when the list is not empty. An absent
  daemon is not an error: the save already succeeded.
- The daemon never writes the file and never accepts a password over this channel; the redacted
  `GET /v1/config` view is the only configuration it returns.

`POST /v1/reboot`:

- The CLI sends the body only after `--yes`; the daemon also requires `confirm: true` (and rejects
  unknown keys), so a stray `curl` cannot reboot the modem.
- A cycle already running returns 409 `busy` (the handler takes the shared `cycle_lock`), so a
  manual reboot cannot race an automatic one.
- Success is `202 Accepted` with `{"accepted":true}`.
- Manual reboot ignores the failure threshold and cooldown, but the attempt is recorded in the
  rolling window **before** the call, so a failed post-send request still starts the cooldown and
  is never retried; a 409 at the cap records nothing. The operator can raise the cap in config.
- **Agent rule:** no agent runs this against a live modem. Tests call the handler with a mocked
  client and assert the call; the live exercise is operator-only (`PINS.md:42-47`).

`POST /v1/stop` sends on the shutdown channel and returns `200 OK` with `{"stopping":true}`; axum's
graceful drain completes that in-flight response before the server exits, then the socket is
unlinked and the process exits 0 through the same path as SIGTERM/SIGINT.

The CLI's `sagemcom daemon reboot --dry-run` prints
`{"dry_run":true,"request":{"method":"POST","path":"/v1/reboot","body":{"confirm":true}}}` and sends
nothing. Without `--dry-run`, `--yes` is required (exit 6, zero requests).

### 11.3 Socket path discovery in the CLI

1. `[control].socket_path` from the resolved `config.toml` (`--config` selects the file).
2. Platform default: macOS `~/Library/Application Support/sagemcom/daemon.sock`; Linux
   `$XDG_RUNTIME_DIR/sagemcom-daemon.sock`, else `$HOME/.local/state/sagemcom/daemon.sock`.

The file must load and validate before any `sagemcom daemon …` command runs, so a missing or
unusable configuration exits 8. If the socket does not exist or refuses the connection, the command
exits 5 (network) with `{"error":{"type":"network","message":"daemon socket not found: …"}}`.

## 12. CLI design

### 12.1 Command tree

The merged tree lives in `cli.rs`: the ten group variants (`host` … `system`) each carry their own
subcommand enum; `dns` and `time` keep their flat read leaves while also accepting an optional `set`
subcommand. RE7 registered the read leaves — the flat top level (`get`, `tree`, `describe`,
`commands`, `paths`, `status`, `info`, `hosts`, `wan`, `fiber`, `lan`, `dns`, `time`, `voice`, `usb`,
`leds`) plus the 17 group read leaves; `login`/`logout` are RE6's. RE8 registered the write leaves;
v1.4.0 adds the default human output and the extension controls below. The table below is the
inventory from `saltrouter-cli` (`source-inventory.md` B3) plus those extensions.

Read policy: a CLI read leaf produces the oracle's raw wire object — the router's own camel-case keys,
unchanged — through the `get_many`/`read_wire_one` seam in `commands.rs::Session`, and passes it to
the output pipeline. The typed, decamelized API (`Device`, `DeviceInfo`, `WanStatus`, `get_hosts`,
`get_wan_status`) stays the library's contract for programmatic consumers; only the projected rows
(`hosts` without `--raw`, the non-raw `wan` row) derive from it. JSON formats print the wire or
projected object unchanged; the human renderer lays out those values. All 82 modem leaf commands and
the 10 groups are registered, plus the `daemon` and `config` groups (95 command leaves in total):
the 23 top-level leaves (16 raw reads including `dns`, `time` and `leds` on/off, plus `login`/`logout`,
and the five root writes `set`, `add`, `delete`, `rpc`, `batch`) and the 59 group/subcommand leaves
(17 oracle reads and the 30 oracle writes, including `reboot`, `factory-reset` and `password` in
`cli.rs::SystemCommand`, plus the 12 v1.4.0 extensions: `host block`/`unblock`/`hide`/`unhide`,
`wifi radio-advanced`, `wifi steering show`/`set`, `wifi mac-filter show`/`set`, `firewall set`,
`time set` and `dns set`).

| Group | Leaves (representative) |
|---|---|
| Flat top level | `status`, `info`, `wan`, `fiber`, `lan`, `time`, `voice`, `usb`, `hosts`, `dns`, `leds on/off`, `get`, `tree`, `describe`, `set`, `add`, `delete`, `rpc`, `batch`, `commands`, `paths`, `login`, `logout` |
| `host` | show, rename, set-type, forget, block, unblock, hide, unhide |
| `wifi` | list, show, set, radios, radio-set, radio-advanced, steering show/set, mac-filter show/set, clients, wps, scan, neighbors |
| `dhcp`, `portfw`, `dmz`, `upnp`, `firewall`, `ddns`, `diag`, `system` | per oracle; `firewall` adds `set` |
| `time`, `dns` | flat reads plus `set` |

The v1.4.0 extension controls are new surface beyond the oracle:

- `wifi steering show` and `wifi steering set` (`--enable`/`--disable`, `--bsd-scheme`,
  `--bss-transition on|off`, `--legacy-band-steering on|off`, `--bounce-window`, `--bounce-counts`,
  `--bounce-dwell`, `--phy-rate`, `--slowest-link-airtime`, `--debug on|off`) read and write
  `Device/WiFi/BandSteering`; `status` is runtime state and can lag `enable` until the Wi-Fi stack
  reloads, and the CLI never reboots the modem to force it.
- `wifi mac-filter show AP` and `wifi mac-filter set AP` (`--mode disabled|blacklist|whitelist`,
  `--add MAC...`, `--remove MAC...`, `--clear`) read and write the access-point
  `MACFiltering/Mode` and rewrite the whole `MACAddresses` list with `setValue`.
- `wifi radio-advanced RADIO` reads the advanced radio leaves; `wifi radio-set` adds the matching
  flags (auto-channel refresh, extension channel, guard interval, beacon/DTIM periods, frag/RTS
  thresholds, retry limits, preamble, packet aggregation and MCS), and `wifi set` adds
  `--wmm`/`--uapsd`/`--direct-multicast on|off`.
- `host block IDENT --hours N`, `host unblock IDENT`, `host hide IDENT` and `host unhide IDENT`
  write `UnblockHoursCount` (N or 0) and `Hidden` (true or false) for the resolved host; the commands
  document only the leaf they write.
- `firewall set [--port-scan-detection on|off] [--block-fragmented on|off]` writes
  `Device/Firewall/PortScanDetection` and `Device/Firewall/BlockFragmentedIPPackets`.
- `time set` (`--enable`/`--disable`, `--server N HOST` repeatable with N 1..=5, `--timezone`,
  `--sync-interval`) writes `Device/Time/Enable`, `NTPServer<N>`, `LocalTimeZone` and
  `NTPSyncInterval`; the flat `time` read is unchanged.
- `dns set` changes the router resolver (`Device/DNS`): `--relay-enable`/`--relay-disable`,
  `--client-enable`/`--client-disable`, `--cache-size`, `--forward-uid UID`,
  `--forward-server IP` (1..=45 characters), `--forward-enable`/`--forward-disable`, and
  `--forward-remove UID` (sends `deleteChild`, so it needs `--yes` unless `--dry-run`). It is
  distinct from `dhcp set --dns`, which changes the DNS servers handed to DHCP clients.
- The `dns` read adds an additive `forwardings` list of `{uid, server, enable}` rows from
  `Relay/Forwardings/Forwarding`, without changing the existing keys; the human `Dns` view renders
  it as a `forwardings:` table.

Global flags: `--host`, `--user/-u`, `--password/-p`, `--config`, `-o/--output`,
`--color <auto|always|never>`, `-f/--fields`, `-w/--where` (repeatable), `-n/--limit`,
`--show-secrets`, `--no-cache`, `--dry-run`, `--yes/-y`.
Flags are accepted globally and after the subcommand, matching the oracle's `output_options` on
every command (`cli.py:59-97`). `--dry-run`/`--yes` are attached per write command in the oracle
(`cli.py:96-101`); the target makes them root-global, a recorded superset. The guards live in
`commands.rs::run_write`/`confirm`, so a global flag cannot bypass them: `--dry-run` prints the
planned `{dry_run:true,actions:[…]}` shape and sends no write, and a destructive leaf without `--yes`
exits 6 and sends nothing. `rpc` gates `reboot`/`reinitialize`; `batch` also gates any `deleteChild`
action; `leds on/off` previews like every other write. A resolver leaf still performs the one read the
oracle uses to resolve its identifier, so `--dry-run` suppresses the write, not that read. Previews
pass through the output pipeline, so a secret-suffixed xpath's `parameters.value` is redacted unless
`--show-secrets` asks for it (`RD-10`). `--no-cache` skips the session cache.

Only three modem settings have a flag: `--host`, `--user` and `--password` replace the corresponding
`[modem]` value for one run and never write the file; `--config` selects the file. Every other modem,
connection and daemon setting comes from `config.toml` (§12.6) and changes only through
`sagemcom config set`. `-o/--output` and `--color` are per-command presentation choices that override
`[output] format` and `[output] color` for one run and never write the file. The default format is
`human` and the default color mode is `auto`; no environment variable sets either.

The `config` group is the only writer of the file, and it runs before a configuration exists:

| Command | Effect |
|---|---|
| `config init [--force]` | Write the complete commented template (0600) at the resolved path; refuse to run as root, and refuse to overwrite without `--force` |
| `config path` | Print the resolved path and whether it exists |
| `config list` | Print every dotted key and its value; the password is `***` unless `--show-secrets` |
| `config get <key>` | Print one value; an unknown key is a usage error with a near match |
| `config set <key> [<value>] [--stdin]` | Coerce to the key's type, validate the whole document, save atomically at 0600, then ask a running daemon to reload |
| `config migrate [--from DIR] [--force] [--import-env-file PATH]` | Map the old `cli.toml`/`daemon.toml` onto the new file and report `carried`, `dropped`, `added` |
| `config doctor` | Print a checklist of the file, its mode, the values, the required keys, the socket, the grant and the service unit; exit 8 for a configuration problem, 5 for an unreachable socket |

`config set` is the only durable mutation. It reads the file, applies one dotted key through
`sagemcom-config::keys::set_partial` (so a new file's other empty required keys do not block the
edit), validates the result, re-renders the canonical template and saves it atomically at 0600.
The re-render replaces operator comments in the file; only the values survive.

`sagemcom daemon …` is **new surface**, not saltrouter parity:

| Command | HTTP |
|---|---|
| `daemon status` | `GET /v1/status` |
| `daemon config show` | `GET /v1/config` |
| `daemon reload` | `POST /v1/reload` |
| `daemon check-now` | `POST /v1/check` |
| `daemon reboot --yes` | `POST /v1/reboot` |
| `daemon stop` | `POST /v1/stop` |

`daemon config show` prints the redacted view and accepts no value. A setting changes through
`sagemcom config set`, which writes the file and posts `/v1/reload`; `daemon reload` is the explicit
equivalent when something else changed the file. Both require the file to load and validate first.

### 12.2 Output pipeline

**Policy.** `human` is the default output format (`Format::default()` and `output.format`); the
machine formats remain available and keep their parity tiers (§5.6). `-o/--output` overrides
`[output] format` for one run, and `--color <auto|always|never>` overrides `[output] color`; neither
writes the file, and no environment variable sets format or color.

Order is fixed: **redact → filter → limit → project → render** (`output.py:130-138`).

- Redaction: `SECRET_KEY = (pass(word|phrase)|secret|presharedkey|wepkey|pin|token)$`,
  case-insensitive, value must be a string, replaced with `"***"` (`output.py:8-21`).
  Exempt values: `""`, `_XMO_WRITE_ONLY_`, `_XMO_UNDEFINED_WRITE_ONLY_` (`output.py:10`).
  `--show-secrets` skips redaction.
- Filter: `key=val`, `key!=val`, `key~substr`, `key>n`, `key<n`; repeatable, AND.
- Limit: list rows only.
- Project: dotted paths; list indexes allowed.
- Render formats:

| Format | Layout | Default |
|---|---|---|
| `human` | Per-command bespoke view or generic layout; ANSI palette when color is on; UTF-8 | Yes (CLI and config default) |
| `json` | Compact JSON, UTF-8 | `batch` default when no `-o` is given and the effective format is `human` |
| `pretty` | Two-space indented JSON, UTF-8 | — |
| `jsonl` | One compact row per line; a non-list is one row | — |
| `tsv` | Header from the union of keys in first-seen order; cells replace tab/newline | — |
| `raw` | A string as-is; other values through the cell renderer | — |

**Human renderer.** `HumanView::from_command` selects a bespoke layout for each command;
`output/human/views/` dispatches device views (`status`, `info`, `hosts`, `host show`, `wan`, `fiber`,
`lan`, `time`, `voice`, `usb`, `leds`, Wi-Fi list/show/radios/clients/steering/mac-filter/
radio-advanced), network views (`dns`, `dhcp`, `portfw`, `dmz`, `upnp`, `firewall`, `ddns`, `diag`)
and meta/system views (`describe`, `tree`, `commands`, `get`, `login`/`logout`, writes, dry-run,
daemon and config). `HumanView::Generic` is the fallback for plain or raw commands (`paths`, `batch`,
`hosts --raw`, `wan --raw`, `wifi neighbors`, `system logs` without `--save`) and for any shape a view
does not handle: scalar values render inline, objects align `key: value` rows, arrays of objects
render aligned tables with headers, scalar arrays join with commas, and empty containers render the
muted `(none)` placeholder. Dry-run selects the preview view for writes and `daemon reboot`. The
generic renderer and every bespoke view compute widths on plain text, so color never changes
alignment and color off emits no escape bytes. The palette comes only from `sagemcom-config`.

**Color.** `Palette::from_config` maps each `output.colors` role to an ANSI SGR code; `default` maps
to the empty code. `auto` turns color on only when the destination stream is a terminal (stdout for
results, stderr for errors and warnings, checked independently); `always` forces it on and `never`
turns it off.

**Batch.** `batch` keeps compact JSON as its default: `run` switches the effective `human` format to
`json` only when no `-o/--output` flag is given and the effective format is `human`. An explicit
`-o human` renders the generic human view, and a configured non-human format is respected.

- Empty render writes nothing (`output.py:137-138`).
- `system logs --save PATH`: the downloaded log text is written with mode 0600 (created 0600, never
  widened) and is passed through the same redaction pass before it is written. This is target
  hardening; the oracle writes the raw text, and the row stays `semantic` (`PARITY.md` §4.3).

Redaction is oracle-exact on byte surfaces. XPath-aware hardening is only for debug output; it
must not change user-visible output.

### 12.3 Exit codes

| Code | Meaning | Source |
|---:|---|---|
| 0 | success | implicit |
| 1 | unexpected (defined, unwired in the oracle) | `cli.py:37` |
| 2 | usage | `cli.py:37` |
| 3 | authentication | `cli.py:37` |
| 4 | router | `cli.py:37` |
| 5 | network | `cli.py:37` |
| 6 | confirmation required | `cli.py:37` |
| 7 | not found | `cli.py:37` |
| 8 | configuration | this workspace; no oracle code |

Mapping from `ApiError`:

- `Authentication`, `Unauthorized`, `LoginRetry`, `MaximumSessionCount` → 3.
- `UnsupportedHost`, `BadRequest`, `Unknown`, `UnknownPath`, `NonWritableParameter`,
  `AccessRestriction`, `InvalidSession`, `Protocol` → 4.
- `Connection`, `Timeout`, `LoginTimeout`, `Tls` → 5.
- `NotSupportedInRest` → 2: the requested method is legacy-only and REST is active.
- Clap usage errors → 2.
- A configuration failure (`CliError::Config`: path, load, parse, validation, save) → 8, and the
  same code from the daemon binary and from `DaemonError::SocketPathMissing`.
- A destructive command without `--yes` → 6.
- A named-entity lookup miss (the oracle's `_not_found` helper) → 7.
- The `sagemcom daemon` group: a 400 from the daemon is `usage` (2) with type `validation`; every
  other status (403/409/500/502) is `router` (4) with the daemon's own error type
  (`forbidden`/`busy`/`cap`/`stuck`/`internal`/`modem`); an unreachable socket is `network` (5).
  An unusable `config.toml` (missing, loose, unreadable, malformed, unknown key, unsupported
  `schema_version`, empty required key, or an unresolved socket path) is `configuration` (8) and
  names the file and the key. A 409 from `check-now` is not retried.

Errors follow the selected format and go to stderr. The default `human` format writes `error:
<message>` plus one trailing newline; the machine error type is omitted. Extras follow in insertion
order: a scalar as `  key: value`, and a container as `  key:` with the generic human rendering
indented below. With color on, `error:` uses the `error` role and extra keys use the `key` role.
Every machine format (`json`, `pretty`, `jsonl`, `tsv`, `raw`) keeps the compact JSON envelope
`{"error":{"type":"…","message":"…"}}` (`output.py:141-142`) with ASCII escaping (`\uXXXX`, astral
scalars as surrogate pairs).

Warnings are written to stderr before stdout, each as a styled line using the `warn` role when
stderr color is on; warnings are always plain text, never the JSON envelope. Color mode is `--color`
when given, else `output.color`; `auto` enables ANSI only when the stream is a terminal, resolved
independently for stdout and stderr. `main.rs` resolves the error and warning style from a
best-effort parse of `config.toml` before the command runs, falling back to `Config::default().output`
when the path cannot be resolved or the file cannot be read or parsed.

### 12.4 Destructive commands

`batch` requires `--yes` when any action is `deleteChild`, `reboot` or `reinitialize`
(`cli.py:442-462`). The `rpc` command requires `--yes` for `reboot`/`reinitialize`
(`cli.py:433-438`), and `system reboot` requires it too (`cli.py:1619-1625`). This is code-level
confirmation. It is separate from the agent hard rule (C1/ADR-009): no agent runs these at all
against a live modem.

### 12.5 Self-introspection and paths

- `commands` walks the `clap` `Command` tree and emits command, args, options and the first
  help line. This is a **semantic** port of `cli.py:272-293`; Click's structure is not cloned.
- `paths` searches `gui_xpaths.json`. Provenance is unresolved (`source-inventory.md` B1, D).
  Until assessed, the asset is **not bundled**; `paths` returns a clear "catalog unavailable"
  error. If the assessment clears it, embed with `include_bytes!` and load once.
- `describe`/`tree` defaults must be enumerated in `source-inventory.md` before implementation;
  do not implement them from memory.

### 12.6 `config.toml`

```toml
schema_version = 1

[modem]
host = ""              # host or URL, e.g. "https://192.0.2.10:8443"; required
port = 80
user = ""              # required
password = ""          # required; prefer `config set modem.password --stdin`
protocol = "auto"      # legacy | rest | auto

[connection]
timeout_secs = 30.0
min_request_interval_ms = 500
ca_cert = ""           # optional extra PEM trust anchor
verify_tls = true
saltrouter_compat = false

[output]
format = "human"       # human | json | pretty | jsonl | tsv | raw
color = "auto"         # auto | always | never

[output.colors]
# ANSI color names, or "default" for no color; `brightblack` aliases `grey`.
heading = "brightcyan"         # section titles and table headers
key = "brightblue"             # object keys and field labels
string = "default"             # string values
number = "brightyellow"        # numeric values
boolean_true = "brightgreen"   # true values and on/active indicators
boolean_false = "brightred"    # false values and off/inactive indicators
null = "grey"                  # null and absent values
info = "brightcyan"            # informational status lines
ok = "brightgreen"             # success results and write confirmations
warn = "brightyellow"          # warning lines on stderr
error = "brightred"            # error lines on stderr and failed states
muted = "grey"                 # secondary text, (none) markers and hints
```

The other sections (`[daemon]`, `[probes]`, `[control]`, `[logging]`) are in §10.1; `config init`
writes the complete commented template. This excerpt shows the part a CLI-only operator touches.
A missing `color` key, a missing `[output.colors]` table, or any missing color item falls back to the
schema defaults; `format` remains required.

Resolution:

1. `--config <path>`.
2. `$XDG_CONFIG_HOME/sagemcom/config.toml`.
3. `$HOME/.config/sagemcom/config.toml`.

There is no environment layer and no `.env`: no environment variable sets a setting, including the
output format or color mode (there is no `NO_COLOR` handling). The per-run overrides are `--host`,
`--user` and `--password` for `[modem]`, `-o/--output` for `[output] format`, and `--color` for
`[output] color`; none writes the file. Every other value comes from the file, and `[connection]`
drives the transport.

The environment variables that survive are not settings: `HOME` and `XDG_CONFIG_HOME` locate the
file, `XDG_CACHE_HOME` locates the session cache, `XDG_RUNTIME_DIR` supplies the Linux default
socket, `XDG_DATA_DIRS` locates the packaging templates, `AGENT`/`SAGEMCOM_ALLOW_AGENT` drive the
daemon's refusal, and `SAGEMCOM_DATA_DIR`/`SAGEMCOM_DAEMON_BINARY` are install-time seams.

The file is written 0600 in a 0700 directory. A mode that grants group or other access is a
configuration error, not a warning, and `config doctor` flags any mode other than 0600. A missing
file is an error that names `sagemcom config init`, not a set of defaults.
`modem.host`, `modem.user` and `modem.password` must be non-empty before any command reaches the
modem; the `config` group itself still runs on an incomplete file.

`--password` on argv is visible in the process list. Prefer
`sagemcom config set modem.password --stdin`, which reads the value from standard input instead.

### 12.7 Session cache

- Directory: `$XDG_CACHE_HOME/sagemcom` or `~/.cache/sagemcom` (`sr_client.py:118-122`).
- File name: `HMAC-SHA512(key, base_url|user|sha512(password))[..16]` + `.json` (ADR-010).
- Key file: `cache.key`, 32 random bytes, hex, mode 0600, created once. If it is missing, create
  it atomically. If it cannot be created or read, disable the cache for this run with a warning;
  never fail the command.
- Owner-only check: a key file or an existing session file that grants group or other access
  (`mode & 0o077 != 0`) disables the cache for this run with a warning, never fails the command
  (`cache.rs::is_private`).
- Content: `{session_id, nonce, request_id, created}`.
- Write after every successful POST; delete on logout and on auth/session errors
  (`sr_client.py:162-182`).
- Atomic write: temp file in the same directory, mode 0600, rename over.
- No TTL. The server drives expiry; an invalid session triggers re-login.
- No file locking. Concurrent CLI runs are allowed to race; the last writer wins and the next
  request re-logins if the session is stale. This mirrors the oracle.

The cache is CLI-side, so the API crate exposes a small public session seam rather than reading the
cache itself. `SessionState { session_id, nonce, request_id }` is `Serialize`/`Deserialize` and its
manual `Debug` redacts both the session id and the nonce; `Client::session_state()` snapshots the
live session, `Client::restore_session(state)` installs it and selects legacy mode, and
`Client::is_logged_in()` (session id `> 0`; the legacy logout sentinel is `-1`, so a `!= 0` test
would treat a logged-out session as live) and `Client::base_url()` (the bare-host form) are the
two predicates `get`/`logout` and the cache key need. `Client::logout()` returns `Ok(())` without
sending `logOut` when `!is_logged_in()` (`client.py:237-243`); a restored session still sends it.
`restore_session` only ever carries a legacy session, so the cache is meaningful for legacy mode
alone.

Raw reads and the cache: `commands.rs::Session` reads through the raw `get_many`/`read_wire_one`
seam, so a cached session is reused identically for the wire objects and for the typed methods. The
typed API remains the library's contract; only the `hosts` rows and the non-raw `wan` row derive from
a typed model (`Device`, `WanStatus`) before rendering. The raw-read policy is in §12.1.

The daemon never uses this cache.

## 13. Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("authentication failed: {0}")]
    Authentication(String),
    #[error("access restricted: {0}")]
    AccessRestriction(String),
    #[error("non-writable parameter: {0}")]
    NonWritableParameter(String),
    #[error("unknown path: {0}")]
    UnknownPath(String),
    #[error("maximum session count reached")]
    MaximumSessionCount,
    #[error("login retry required: {0}")]
    LoginRetry(String),
    #[error("invalid session: {0}")]
    InvalidSession(String),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("unsupported host: {0}")]
    UnsupportedHost(String),
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("unknown: {0}")]
    Unknown(String),
    #[error("connection failed: {0}")]
    Connection(String),
    #[error("request timed out")]
    Timeout,
    #[error("login timed out")]
    LoginTimeout,
    #[error("tls error: {0}")]
    Tls(String),
    #[error("protocol error: {0}")]
    Protocol(String),
}

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("connection failed: {0}")]
    Connect(String),             // never reached the wire
    #[error("request failed after send: {0}")]
    Io(String),                  // sent; the exchange then failed
    #[error("request timed out")]
    Timeout,
    #[error("tls error: {0}")]
    Tls(String),
}
```

- `LoginTimeout` is the login-specific timeout. Connect and OS failures stay `Connection`: the
  oracle's `LoginConnectionException` branch is unreachable in the ported flow.
- `TransportError` splits `Connect` (never sent), `Io` (sent, exchange failed), `Timeout` and `Tls`.
  `from_transport` maps `Connect`/`Io` to `Connection` and `Timeout`/`Tls` one-to-one. The retry
  loop treats `Connect` as retryable, `Io` only under `Full`, and `Timeout`/`Tls` never.
- `Authentication` is a kind of `Unauthorized`. Rust has no inheritance; `is_unauthorized()` covers
  `Authentication` and `Unauthorized`, preserving the oracle's catch-equivalence
  (`exceptions.py:30`).
- `is_relogin_trigger()` covers `Authentication`, `LoginRetry`, `LoginTimeout` and `InvalidSession`,
  the oracle's re-login tuple (`client.py:653-663`). Connection, timeout, TLS, unknown-path and
  plain `Unauthorized` errors propagate without a re-login.
- Mapping is description-string based, split across two stages exactly as the oracle:
  request-level and action-level (`action_error_exception_handler.py:41-94`). Do not key on
  numeric codes for the python oracle; numeric codes belong to the saltrouter compatibility
  mode.
- `NotSupportedInRest` rejects a legacy-only method while REST is active
  (`client.py:587-592`); the CLI maps it to exit 2 (`usage`).
- No `unwrap`/`expect` in production. A poisoned lock is mapped to `Protocol("lock poisoned")`,
  not a panic.

## 14. Logging and redaction

- Daemon: `tracing`. `logging.filter` sets the level (default `info`); `RUST_LOG` is not read.
  Fields: cycle outcome, step, failure count, cooldown, reboot reason, socket path. Never: password,
  auth key, cnonce, session id, cookie value.
- The rotating sink, its paths, the `[logging]` fields, and the event list are §10.9.
  macOS tees to stdout and its own rotating `~/Library/Logs/sagemcom-daemon.log` (0600, five files of
  10 MiB); launchd keeps `StandardErrorPath` for stderr and sets no `StandardOutPath`. Linux writes
  to journald unless a file is selected explicitly.
- CLI: no `tracing` (the runbook bans it for the bespoke output). Errors use the human
  `error: <message>` line by default; the machine formats keep the JSON envelope.
- The library's `Debug` implementations redact with the literal `<redacted>`: `ClientConfig`
  (password), `Session` (session id, nonce), and `EnvelopeBody` (session id, auth key). `WanStatus`
  and the models carry no secrets. The redaction is asserted by tests, not by a comment.

## 15. Testing strategy

### 15.1 Layers

| Layer | Tool | What it proves |
|---|---|---|
| Pure unit | `rstest` | Digests, decamelize, redaction, policy decision, config validation |
| Component | `mockall` + `tokio::test` | Envelope shape, retry policy, error mapping, session transitions |
| Contract | frozen fixtures | Response parsing, model mapping, error map |
| Integration | fake modem (`axum` on loopback) | Login, get/set, REST, `get_logs` second GET |
| Daemon | paused time + mock probes | Ladder branches, cooldown, cap, no-overlap |
| Control plane | real UDS + `reqwest` | Endpoints, validation, permissions, stop/unlink |
| CLI | `assert_cmd` + fixtures | Output renderers, exit codes, config precedence |
| Proof | Kani | Pure leaf logic (below) |
| Operator-only | manual script | Live reboot acceptance (not CI) |

### 15.2 Kani harnesses

Kani runs on pure functions only. Suggested set:

1. `auth::hex_len`: MD5 output is 32 hex chars, SHA512 is 128, for arbitrary input; no panic.
2. `auth::md5_nonce_shape`: the composed string is well-formed for all nonces in range.
3. `quote::xpath`: the safe set is preserved, other bytes are percent-encoded, output is valid
   ASCII.
4. `decamelize`: never panics; already-snake keys are unchanged; no key becomes empty.
5. `policy::decide`: total over all inputs; a reboot is never returned while cooling down or at
   the cap; the counter stays within `0..=threshold`.
6. `policy::window`: pruning never panics; the window length is bounded by
   `max_reboots_per_run + 1`.
7. `config::validate`: rejects zero/negative interval, timeout and threshold; accepts defaults.

Kani needs nightly and a separate CI job; it does not gate the normal test job.

### 15.3 Coverage and CI gates

- The `unit` CI merge-gate job runs `cargo nextest run -P unit`; the coverage job also instruments
  `-P functional`, because the CLI dispatch and handlers are `kind(test)` tests. `-P integration` is
  still a local release gate (run before a tag per `CI-AND-RELEASE.md` §4.9), not a CI job.
- Coverage is line **and** branch over the merged `unit` + `functional` profiles: two
  `cargo llvm-cov nextest --no-report --branch` runs, then `cargo llvm-cov report`, plus
  `lines.percent >= 90`, `branches.percent >= 90` and a non-zero branch count on the JSON report
  (`CI-AND-RELEASE.md` §4.5).
- `cargo fmt --check`, `clippy -D warnings`, `rustdoc -D warnings`, `cargo test --doc`,
  `cargo deny`, `cargo machete`, `cargo hack --rust-version`.
- A live SHA512 smoke test is operator-run, not CI.
- Byte-exact golden tests only where the three conditions hold; otherwise shape assertions.

### 15.4 Reboot is always mocked in agent-run tests

| Test | Mock behaviour | Assertion |
|---|---|---|
| `api_reboot_action` | returns the login/reboot fixture | one POST, action `reboot`, xpath `Device`, `source: GUI` |
| `api_reboot_connector_only` | connector error twice, then success; I/O error after send | retried on connector only; an I/O failure is sent once |
| `api_reboot_rest` | 204, JSON, text, then I/O error after send | one POST `/api/v1/device/reboot`, no legacy POST, null/value/text result, no resend after send |
| `daemon_reboot_after_threshold` | mock client records `reboot` | called exactly once at N failures |
| `daemon_no_reboot_on_link_down` | link probe down | `reboot` never called |
| `daemon_cooldown` | time advanced | no second reboot inside cooldown |
| `daemon_cap` | 12 recorded reboots | 13th refused |
| `control_reboot_requires_confirm` | mock client | 400 without `confirm`, 202 with it |

No automated test opens a connection to the real modem. Integration tests bind `127.0.0.1:0`. The
live reboot procedure lives in `CI-AND-RELEASE.md` and is marked operator-only.

### 15.5 Fixtures

The 90 committed fixtures (`fixtures/python-sagemcom-api/`): 11 copied from the oracle's test tree
(login success/auth error/invalid session/retry error, xpath value/invalid path/unknown path/mixed
errors, device info, device info partial, hosts), one live-readonly WAN `IP_DATA` reply, and 78
synthesized shapes (`oracle: false`). The synthesized set covers the API shapes (port mappings,
speed-test results, the redacted logs shape), the RE7 CLI read fixtures, and the RE8 write
`--dry-run` action shapes, including the 19 dry-run fixtures added by the post-merge audit.
`PortMapping` and `SpeedTestResult` have **synthesized** fixtures only, so they cannot flip a parity
row to `match` (`PARITY.md` §5.6). `WanStatus` has a live-readonly capture and no typed oracle.

### 15.6 Fake modem

An `axum` server on loopback:

- `POST /cgi/json-req`: parse the form, decode `req`, dispatch on the first action method,
  return a fixture; record the request for assertions.
- `POST /api/v1/login`, `POST /api/v1/logout`, `GET /api/v1/device`, `GET /api/v1/home`,
  `GET /api/v1/hosts`, `POST /api/v1/device/reboot`: minimal JSON.
- A TCP listener for the daemon's step-2 probe.
- Configurable failure modes: connection refused, timeout, 500, invalid JSON, non-UTF-8 bytes.

In the repository today the fake modem is legacy-only: only `POST /cgi/json-req` is implemented.
The REST typed parsers are unit-tested through the `Transport` seam because the merge gate is
unit-only (`CI-AND-RELEASE.md` §4.9); RE2 recorded the same deviation for the REST login/cookie rows.

## 16. Migration and incrementality

### 16.1 Epic order

| Epic | Content | Exit gate |
|---|---|---|
| A. API foundation | workspace, transport, auth, envelope, errors, fixtures | All four auth methods pass fixtures; envelope is wire-exact |
| B. Typed API | models, typed methods, REST, `get_wan_status`, retries | Fixtures + fake modem; 90/90 coverage |
| C. CLI skeleton | clap root, output, config, cache, login/logout, `get` | Output and exit-code parity on read paths |
| D. CLI parity | all 70 leaves + 10 groups, `batch`, `commands`, `paths` | Parity matrix signed off; 61 untested oracle paths have synthesized cases |
| E. Daemon core | config, ladder, probes, policy, logging | Ladder unit tests; fake modem; no reboot in tests |
| F. Control plane | axum UDS, endpoints, CLI `daemon` group | Socket integration test; permissions test |
| G. Packaging | plist/systemd templates, install/uninstall, release CI | Operator install on macOS ARM and Linux |
| H. Cutover | side-by-side run, operator acceptance | Python can be removed |

Each epic is one PR series on a `topic/*` branch, squash-merged. Tests come first.

### 16.2 Incremental cuts

- **API first.** The CLI cannot start until login, getValue and models work.
- **Read-only CLI first.** `status`, `wan`, `info`, `hosts`, `get` prove the stack before any
  write path.
- **Writes behind `--yes`.** `set`/`add`/`delete`/`batch` land after read parity.
- **Daemon after CLI.** It reuses a proven client and config loader.
- **Control plane last in the daemon.** The watchdog works standalone before the CLI can drive
  it.

### 16.3 Coexistence and rollback

- The Rust CLI installs as `sagemcom`; the Python tool stays as `saltrouter`. They do not share
  a session cache or config file.
- The Rust CLI imports the old files once, through `sagemcom config migrate` (and
  `--import-env-file` for the password); afterwards it reads only `config.toml` and no environment
  setting.
- Rollback is uninstall: stop and remove the service, delete the binaries. No data migration, no
  destructive change. The modem is untouched.
- **Distribution and update.** macOS installs and updates through a Homebrew cask
  (`brew install --cask sagemcom`, `brew upgrade --cask sagemcom`); Linux installs and updates through
  an apt repository on GitHub Pages (`apt update && apt upgrade sagemcom`), or the one-shot
  `curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/install.sh | bash`. There is **no CLI
  self-updater**: the package manager owns the binaries, and the running daemon is restarted through
  its service manager after an upgrade (`docs/runbooks/updating.md`).

## 17. Open questions

| # | Question | Owner | Blocks |
|---|---|---|---|
| 1 | Does the target firmware accept the REST `/api/v1` login and cookie flow? | Interop | REST parity rows |
| 2 | Exact `WanStatus` xpath set (`IP_DATA` and fields) — **closed 2026-12-06:** the leaves are `cli.py:892-916`, confirmed by the live `IP_DATA` capture (`docs/captures/live-read-20261206T160458.txt:34`); unknown leaves stay `None` (§5.2; RE4 RT50) | Interop | Daemon step 3 |
| 3 | `pyhumps` acronym output for `SNMP`, `CLID`, `gui_firmware_version`, `guiapi_version` | API | Legacy model field names — **closed 2026-12-06:** `docs/spikes/03-pyhumps.md` (RT03) pins the literal table; `SNMP`/`CLID` need `#[serde(rename)]` and three `Device` fields drop (RE3 sheet RT39) |
| 4 | saltrouter transport redirect and timeout details (timeout default is 30 s, `sr_client.py:147`) | API/CLI | `None` policy parity |
| 5 | `gui_xpaths.json` provenance | Licensing | `paths` bundling |
| 6 | Does the pinned axum version serve a `UnixListener` directly? | Daemon | Control-plane implementation shape |
| 7 | macOS peer-credential API (`getpeereid` via `UCred`) availability | Daemon | Optional hardening |
| 8 | Byte-exact float formatting: which surfaces really match Python? | CLI | Tier downgrades in `PARITY.md` |
| 9 | UTC timestamp formatting without `chrono` | Daemon | `/v1/status` body — **closed 2026-12-06:** `format_timestamp(epoch, offset)` uses an explicit UTC offset and no `chrono` (RD-3; RE3 sheet RT41) |
| 10 | Should a successful probe shorten a cooldown? (Current design: no.) | Architect | None; recorded |

Items 1–5 are inherited from the plan and `source-inventory.md`. Items 6–10 are implementation
decisions this design made explicit so they are not rediscovered mid-epic.
