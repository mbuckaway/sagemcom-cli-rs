# Probe 02 — `axum` over `UnixListener`

| Field | Value |
|---|---|
| Task | RT02 |
| Status | `PASS` |
| Date | 2026-12-06 |
| Host | `Darwin 27.3.0 arm64` |
| Decision unblocked | `RFR-69` — daemon self-spec §6.4 control-plane shape (shape only) |
| Blocking | none |

This probe proves three things for the daemon control plane in `DESIGN.md` §11.1:

1. `axum` 0.8 `serve` accepts a `tokio::net::UnixListener` directly; no `hyper` accept loop is
   needed.
2. A request to `GET /v1/status` travels over a Unix domain socket and returns the expected body.
3. The socket mode can be set to `0600` after `bind` and before the first `accept`.

No TCP port is opened, and no modem is contacted. The throwaway tree was deleted after the run.

## 1 Red step — the failing test written first

The test below was written before any implementation. It starts a router over a `UnixListener`
bound in `std::env::temp_dir()`, then fetches `GET /v1/status` with the `hyper` 1 `http1` client
and asserts the exact body.

`src/tests.rs`:

```rust
use std::os::unix::fs::PermissionsExt;

use bytes::Bytes;
use http::{Request, StatusCode};
use http_body_util::{BodyExt, Empty};
use hyper_util::rt::TokioIo;
use tokio::net::{UnixListener, UnixStream};

use super::router;

fn socket_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("re0-rt02-{}.sock", std::process::id()))
}

fn socket_mode(path: &std::path::Path) -> std::io::Result<u32> {
    Ok(std::fs::metadata(path)?.permissions().mode() & 0o777)
}

#[tokio::test]
async fn test_uds_status_returns_status_json() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: bind a Unix socket in the temp dir, then lock it down to 0600
    // before the server starts accepting.
    let path = socket_path();
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    assert_eq!(socket_mode(&path)?, 0o600);
    // The bound address is a pathname, so this listener is AF_UNIX and has no TCP port.
    assert_eq!(listener.local_addr()?.as_pathname(), Some(path.as_path()));

    let server = tokio::spawn(async move { axum::serve(listener, router()).await });

    // Act: one HTTP/1.1 request over the Unix socket.
    let stream = UnixStream::connect(&path).await?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(connection);
    let request = Request::builder()
        .method("GET")
        .uri("/v1/status")
        .header("host", "localhost")
        .body(Empty::<Bytes>::new())?;
    let response = sender.send_request(request).await?;
    let status = response.status();
    let body = response.into_body().collect().await?.to_bytes();

    // Assert: exact status and exact body bytes.
    assert_eq!(status, StatusCode::OK);
    assert_eq!(&body[..], br#"{"status":"ok"}"#);

    server.abort();
    let _ = std::fs::remove_file(&path);
    Ok(())
}
```

The library held only the test-module declaration, so `super::router` did not exist yet.

Command and output:

```console
$ cargo nextest run --no-fail-fast
   Compiling re0-rt02-axum-uds v0.1.0 (/private/tmp/re0-rt02-axum-uds)
error[E0432]: unresolved import `super::router`
 --> src/tests.rs:9:5
  |
9 | use super::router;
  |     ^^^^^^^------
  |            |
  |            no `router` in the root
error: could not compile `re0-rt02-axum-uds` (lib test) due to 1 previous error
```

Exit code: `101`. The test failed because the implementation was missing, as the Red step requires.

## 2 The shape that compiled and ran

`axum` 0.8.9 implements its `Listener` trait for `tokio::net::UnixListener` on Unix. The registry
source confirms it at
`axum-0.8.9/src/serve/listener.rs:46`:

```rust
#[cfg(unix)]
impl Listener for tokio::net::UnixListener {
    type Io = tokio::net::UnixStream;
    type Addr = tokio::net::unix::SocketAddr;
```

The address type is `tokio::net::unix::SocketAddr`, which has no port. The shortest serving shape
is therefore a plain `axum::serve` call with no `hyper` accept loop:

`src/lib.rs`:

```rust
#![forbid(unsafe_code)]

use axum::{Router, routing::get};

/// Return the control-plane router.
pub fn router() -> Router {
    Router::new().route("/v1/status", get(status))
}

async fn status() -> &'static str {
    r#"{"status":"ok"}"#
}

#[cfg(test)]
mod tests;
```

The server runs as `axum::serve(listener, router())` inside `tokio::spawn`. The `hyper` 1
`http1` client connects with `UnixStream::connect` and `TokioIo`. This shape compiled with the
`axum` default features; no feature override was needed. The short `hyper` `http1` accept loop was
not required and was not used.

### 2.1 Green run

```console
$ cargo nextest run --no-fail-fast
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.67s
────────────
 Nextest run ID 9e327395-cec0-4b36-b66f-985c5e26828d with nextest profile: default
    Starting 1 test across 1 binary
        PASS [   0.009s] (1/1) re0-rt02-axum-uds tests::test_uds_status_returns_status_json
────────────
     Summary [   0.009s] 1 test run: 1 passed, 0 skipped
```

Exit code: `0`. `cargo nextest list` printed the one test name:

```console
re0-rt02-axum-uds tests::test_uds_status_returns_status_json
```

Toolchain: `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)`,
`cargo-nextest 0.9.152 (26ebeda79 2026-11-13)`.

## 3 Exact resolved dependency versions

`cargo metadata --format-version 1` resolved these versions. `cargo tree -e normal --depth 2`
showed the same tree.

| Crate | Version |
|---|---|
| `axum` | `0.8.9` |
| `axum-core` | `0.5.6` |
| `tokio` | `1.54.1` |
| `tokio-macros` | `2.7.2` |
| `hyper` | `1.13.0` |
| `hyper-util` | `0.1.21` |
| `http` | `1.6.0` |
| `http-body` | `1.1.0` |
| `http-body-util` | `0.1.5` |
| `tower` | `0.5.3` |
| `tower-service` | `0.3.3` |
| `bytes` | `1.12.2` |
| `matchit` | `0.8.4` |

Probe manifests are throwaway and are not committed, so these versions are a record, not a pin.
The first real manifest (RT08) pins the chosen versions in `[workspace.dependencies]`.

## 4 Socket mode `0600` before the first accept

**Answer: yes.** `std::fs::set_permissions` on the socket path after `UnixListener::bind` and
before `axum::serve` (before the first `accept`) sets the mode to `0600`. The test does it as
arrangement and asserts the result before the server task is spawned:

```rust
let listener = UnixListener::bind(&path)?;
std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
assert_eq!(socket_mode(&path)?, 0o600);
```

A supplementary example, `examples/bind_mode.rs`, bound one socket and left it, then bound a second
socket and set it to `0600`, and printed `ls -l` for each:

```console
after_bind: mode=755 ls=srwxr-xr-x@ 1 mark  staff  0 Dec  6 13:37 /var/folders/.../T/re0-rt02-raw-14011.sock
after_chmod_0600: mode=600 ls=srw-------@ 1 mark  staff  0 Dec  6 13:37 /var/folders/.../T/re0-rt02-locked-14011.sock
```

`bind` created the socket with mode `0755` (umask-derived). The `set_permissions` call changed it
to `0600` before any accept. A `socket2` pre-bind path is not needed.

Residual window: for an instant between `bind` and `set_permissions`, the socket file is `0755`.
`DESIGN.md` §11.1 already requires the parent directory to be `0700` and owned by the daemon's
uid, so another user cannot reach the socket path during that window. The design's "bind; chmod
`0600`" sequence is therefore sound.

## 5 No TCP port was opened

The listener was given to `axum::serve` as a `tokio::net::UnixListener`, whose bound address is
`tokio::net::unix::SocketAddr`. The test asserts that address is a pathname:

```rust
assert_eq!(listener.local_addr()?.as_pathname(), Some(path.as_path()));
```

The client connected with `tokio::net::UnixStream`. A grep of the probe source for TCP symbols
returned no match:

```console
$ grep -rnE 'TcpListener|TcpStream|TcpConnector|std::net|SocketAddr|bind\(.*:0' src examples
NO_TCP_SYMBOLS
```

No `TcpListener`, no `TcpStream`, no TCP connector and no `:0` bind exists. All traffic in this
probe is AF_UNIX.

## 6 Cleanup

The throwaway tree was deleted:

```console
$ rm -rf /tmp/re0-rt02-axum-uds
```

A check with `test -e /tmp/re0-rt02-axum-uds` printed `ABSENT`.

`git status --porcelain` in the repository:

```console
 M docs/spikes/00-index.md
?? docs/spikes/01-toolchain.md
?? docs/spikes/02-axum-uds.md
```

`02-axum-uds.md` is the only path this probe added. The `00-index.md` modification and
`01-toolchain.md` are RT01's pre-existing uncommitted work; RT02 did not edit the index. Other
RE0.P0 probes may add their own `docs/spikes/` files concurrently; RT02 touched none of them.

## 7 Decision and blocking

- **Decision unblocked:** `RFR-69` — the daemon control plane can use `axum` 0.8 `serve` directly
  over `tokio::net::UnixListener`. No `hyper` `http1` accept loop is required. This settles the
  daemon self-spec §6.4 shape only; it makes no parity claim.
- **Mode `0600`:** can be set after `bind` and before the first `accept` with
  `std::fs::set_permissions`; observed `srw-------`.
- **No TCP:** the listener and client are AF_UNIX only.
- **Blocking:** none.
