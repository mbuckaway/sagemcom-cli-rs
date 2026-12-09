// SPDX-License-Identifier: MIT

//! Serve the control plane over a local Unix-domain socket.
//!
//! [`bind`] validates the parent directory, clears a stale socket, binds,
//! restricts the socket to mode 0600 and records its `(uid, dev, ino)` identity.
//! [`serve`] answers the router over the bound listener and drains inside
//! [`SERVE_DRAIN`] after the shutdown signal. [`run`] combines both and unlinks
//! the socket when it stops.
//!
//! The transport is a Unix-domain socket only: this module never listens on
//! TCP, and a peer whose uid differs from the daemon's own uid receives a 403.
//! Binding happens in `daemon::run` and in the explicit test constructors; a
//! unit test never binds the operator's default socket (`DESIGN.md` §11.1).

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::connect_info::Connected;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::serve::IncomingStream;
use axum::{Json, Router};
use serde_json::{Map, Value, json};
use tokio::net::{UnixListener as TokioUnixListener, UnixStream};
use tokio::sync::watch;

use crate::config;
use crate::state::{Shared, status_body};

/// Set the seconds that a graceful shutdown may drain before the server stops.
pub const SERVE_DRAIN: Duration = Duration::from_secs(2);

/// Set the seconds that the live-socket probe may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// Set the longest socket path that `bind` accepts on Linux.
#[cfg(target_os = "linux")]
const MAX_SOCKET_PATH: usize = 107;

/// Set the longest socket path that `bind` accepts on macOS.
#[cfg(not(target_os = "linux"))]
const MAX_SOCKET_PATH: usize = 103;

/// Report why the control socket could not be bound, or served.
#[derive(Debug, thiserror::Error)]
pub enum ControlError {
    /// Report a socket path that a protocol structure cannot hold.
    #[error("the socket path is {length} bytes; the maximum is {max}")]
    PathTooLong {
        /// Set the byte length of the configured path.
        length: usize,
        /// Set the longest path that the platform accepts.
        max: usize,
    },
    /// Report a socket parent that cannot be read.
    #[error("cannot read the socket parent {path}: {source}")]
    Parent {
        /// Set the socket parent path.
        path: PathBuf,
        /// Hold the operating-system error.
        #[source]
        source: io::Error,
    },
    /// Report a socket parent that cannot be created.
    #[error("cannot create the socket parent {path}: {source}")]
    CreateParent {
        /// Set the socket parent path.
        path: PathBuf,
        /// Hold the operating-system error.
        #[source]
        source: io::Error,
    },
    /// Report a socket parent that is not a directory.
    #[error("the socket parent {path} must be a directory")]
    ParentNotDirectory {
        /// Set the socket parent path.
        path: PathBuf,
    },
    /// Report a socket parent that another user can access.
    #[error("the socket parent {path} must be private (mode 0700)")]
    ParentNotPrivate {
        /// Set the socket parent path.
        path: PathBuf,
    },
    /// Report a socket parent that belongs to another user.
    #[error("the socket parent {path} must be owned by the daemon user")]
    ParentForeignOwner {
        /// Set the socket parent path.
        path: PathBuf,
    },
    /// Report a `HOME` directory that cannot be read for the owner check.
    #[error("cannot read the HOME directory {path} for the socket owner check: {source}")]
    Home {
        /// Set the home directory path.
        path: PathBuf,
        /// Hold the operating-system error.
        #[source]
        source: io::Error,
    },
    /// Report a path that a live socket occupies.
    #[error("the socket path {path} is occupied by a live socket, possibly another daemon")]
    LiveSocket {
        /// Set the socket path.
        path: PathBuf,
    },
    /// Report a path that holds something other than a socket.
    #[error("the socket path {path} is not a socket; remove it or choose another path")]
    NotASocket {
        /// Set the socket path.
        path: PathBuf,
    },
    /// Report a stale socket that cannot be removed.
    #[error("cannot unlink the stale control socket {path}: {source}")]
    Unlink {
        /// Set the socket path.
        path: PathBuf,
        /// Hold the operating-system error.
        #[source]
        source: io::Error,
    },
    /// Report a socket path that another process bound first.
    #[error("the socket path {path} is occupied (possibly a second daemon)")]
    Occupied {
        /// Set the socket path.
        path: PathBuf,
    },
    /// Report a failed bind.
    #[error("cannot bind the control socket {path}: {source}")]
    Bind {
        /// Set the socket path.
        path: PathBuf,
        /// Hold the operating-system error.
        #[source]
        source: io::Error,
    },
    /// Report a failed `chmod` of the bound socket.
    #[error("cannot set the control socket mode on {path}: {source}")]
    Permissions {
        /// Set the socket path.
        path: PathBuf,
        /// Hold the operating-system error.
        #[source]
        source: io::Error,
    },
    /// Report a bound socket whose metadata cannot be read.
    #[error("cannot read the bound control socket {path}: {source}")]
    Metadata {
        /// Set the socket path.
        path: PathBuf,
        /// Hold the operating-system error.
        #[source]
        source: io::Error,
    },
    /// Report a path that cannot be probed.
    #[error("cannot probe the socket path {path}: {source}")]
    Probe {
        /// Set the socket path.
        path: PathBuf,
        /// Hold the operating-system error.
        #[source]
        source: io::Error,
    },
}

/// Hold one bound control socket and the identity that unlink compares.
#[derive(Debug, Clone)]
pub struct BoundControl {
    /// Hold the bound listener behind a shared handle.
    listener: Arc<UnixListener>,
    /// Hold the socket path.
    path: PathBuf,
    /// Hold the uid that owns the socket.
    uid: u32,
    /// Hold the device of the bound socket inode.
    dev: u64,
    /// Hold the inode number of the bound socket.
    ino: u64,
}

impl BoundControl {
    /// Return the socket path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Return the uid that owns the socket.
    #[must_use]
    pub fn owner_uid(&self) -> u32 {
        self.uid
    }

    /// Remove the socket only when the path still names the bound inode.
    ///
    /// # Errors
    ///
    /// Return the error of a metadata read or a failed unlink.
    pub fn unlink_if_ours(&self) -> io::Result<()> {
        let metadata = match fs::symlink_metadata(&self.path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        if metadata.dev() != self.dev || metadata.ino() != self.ino {
            return Ok(());
        }
        fs::remove_file(&self.path)
    }

    /// Return the listener as a Tokio listener, ready to serve.
    fn into_tokio_listener(self) -> io::Result<TokioUnixListener> {
        let listener = self.listener.try_clone()?;
        listener.set_nonblocking(true)?;
        TokioUnixListener::from_std(listener)
    }
}

/// Bind the control socket at `path` after it validates the parent directory.
///
/// The parent must be a directory with mode 0700, and it must belong to the
/// user that owns `$HOME` when the environment supplies a home directory. A
/// missing parent is created with mode 0700. A path that a live socket occupies
/// is refused; a stale socket is unlinked; a path that holds another file is
/// refused. The bound socket then gets mode 0600 (`DESIGN.md` §11.1).
///
/// # Errors
///
/// Return [`ControlError`] when the path is too long, the parent fails a check,
/// the existing path cannot be probed or unlinked, or the bind fails.
pub async fn bind(path: &Path) -> Result<BoundControl, ControlError> {
    let home = config::process_env("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    bind_with_home(path, home.as_deref()).await
}

/// Bind the control socket with an explicit home directory anchor.
///
/// A unit test passes `None` to exercise the mode-only check, or an absent path
/// to exercise the unreadable-home check. A live bind passes the value of
/// `$HOME` from [`config::process_env`].
async fn bind_with_home(path: &Path, home: Option<&Path>) -> Result<BoundControl, ControlError> {
    let length = path.as_os_str().len();
    if length > MAX_SOCKET_PATH {
        return Err(ControlError::PathTooLong {
            length,
            max: MAX_SOCKET_PATH,
        });
    }
    ensure_private_parent(path, home_uid(home)?)?;
    clear_stale_socket(path).await?;
    let listener = bind_listener(path)?;
    finish_bind(listener, path)
}

/// Return the uid that owns the home directory, or `None` without one.
fn home_uid(home: Option<&Path>) -> Result<Option<u32>, ControlError> {
    let Some(home) = home else {
        return Ok(None);
    };
    let metadata = fs::metadata(home).map_err(|source| ControlError::Home {
        path: home.to_path_buf(),
        source,
    })?;
    Ok(Some(metadata.uid()))
}

/// Return the parent of one socket path, naming the current directory when the
/// path is bare.
fn parent_of(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// Require a private parent directory, and create it with mode 0700 if missing.
fn ensure_private_parent(path: &Path, home_uid: Option<u32>) -> Result<(), ControlError> {
    let parent = parent_of(path);
    let metadata = match fs::metadata(parent) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            create_private_dir(parent)?;
            fs::metadata(parent).map_err(|source| ControlError::Parent {
                path: parent.to_path_buf(),
                source,
            })?
        }
        Err(source) => {
            return Err(ControlError::Parent {
                path: parent.to_path_buf(),
                source,
            });
        }
    };
    if !metadata.is_dir() {
        return Err(ControlError::ParentNotDirectory {
            path: parent.to_path_buf(),
        });
    }
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(ControlError::ParentNotPrivate {
            path: parent.to_path_buf(),
        });
    }
    if home_uid.is_some_and(|uid| metadata.uid() != uid) {
        return Err(ControlError::ParentForeignOwner {
            path: parent.to_path_buf(),
        });
    }
    Ok(())
}

/// Create one directory with mode 0700.
fn create_private_dir(path: &Path) -> Result<(), ControlError> {
    fs::DirBuilder::new()
        .mode(0o700)
        .create(path)
        .map_err(|source| ControlError::CreateParent {
            path: path.to_path_buf(),
            source,
        })
}

/// Report a live socket, unlink a stale one, and ignore an absent path.
async fn clear_stale_socket(path: &Path) -> Result<(), ControlError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(source) => {
            return Err(ControlError::Probe {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    if !metadata.file_type().is_socket() {
        return Err(ControlError::NotASocket {
            path: path.to_path_buf(),
        });
    }
    probe_socket(path).await
}

/// Probe one existing socket and unlink it only when it is stale.
async fn probe_socket(path: &Path) -> Result<(), ControlError> {
    match tokio::time::timeout(PROBE_TIMEOUT, UnixStream::connect(path)).await {
        Ok(Ok(_stream)) => Err(ControlError::LiveSocket {
            path: path.to_path_buf(),
        }),
        Ok(Err(error)) if error.kind() == io::ErrorKind::ConnectionRefused => fs::remove_file(path)
            .map_err(|source| ControlError::Unlink {
                path: path.to_path_buf(),
                source,
            }),
        Ok(Err(error)) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Ok(Err(source)) => Err(ControlError::Probe {
            path: path.to_path_buf(),
            source,
        }),
        Err(_elapsed) => Err(ControlError::LiveSocket {
            path: path.to_path_buf(),
        }),
    }
}

/// Bind the listener, mapping an address conflict to its own error.
fn bind_listener(path: &Path) -> Result<UnixListener, ControlError> {
    UnixListener::bind(path).map_err(|source| match source.kind() {
        io::ErrorKind::AddrInUse => ControlError::Occupied {
            path: path.to_path_buf(),
        },
        _ => ControlError::Bind {
            path: path.to_path_buf(),
            source,
        },
    })
}

/// Restrict the socket mode, capture its identity, and build the handle.
fn finish_bind(listener: UnixListener, path: &Path) -> Result<BoundControl, ControlError> {
    let restrict = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    if let Err(source) = restrict {
        remove_best_effort(path);
        return Err(ControlError::Permissions {
            path: path.to_path_buf(),
            source,
        });
    }
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(source) => {
            remove_best_effort(path);
            return Err(ControlError::Metadata {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    Ok(BoundControl {
        listener: Arc::new(listener),
        path: path.to_path_buf(),
        uid: metadata.uid(),
        dev: metadata.dev(),
        ino: metadata.ino(),
    })
}

/// Remove one path and ignore a failure, because the caller reports another error.
fn remove_best_effort(path: &Path) {
    if let Err(error) = fs::remove_file(path) {
        tracing::debug!(%error, "cannot remove the control socket after a bind failure");
    }
}

/// Serve the router over one bound socket until the shutdown signal.
///
/// The peer check accepts only the uid that the caller stored in
/// [`Shared::owner_uid`], so the caller sets it before it serves. After the
/// shutdown signal, the server drains for at most [`SERVE_DRAIN`].
///
/// # Errors
///
/// Return the error of a listener conversion, or of the server itself.
pub async fn serve(
    bound: BoundControl,
    shared: Arc<Shared>,
    shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let listener = bound.into_tokio_listener()?;
    let service =
        router(shared.owner_uid(), shared).into_make_service_with_connect_info::<PeerCred>();
    let mut graceful = shutdown.clone();
    let served = axum::serve(listener, service)
        .with_graceful_shutdown(async move { wait_for_shutdown(&mut graceful).await });
    let served = std::future::IntoFuture::into_future(served);
    tokio::pin!(served);
    let mut drain = shutdown;
    tokio::select! {
        result = &mut served => result,
        () = wait_for_shutdown(&mut drain) => {
            match tokio::time::timeout(SERVE_DRAIN, &mut served).await {
                Ok(result) => result,
                Err(_elapsed) => {
                    tracing::warn!(
                        drain_secs = SERVE_DRAIN.as_secs(),
                        "the control plane did not drain in time"
                    );
                    Ok(())
                }
            }
        }
    }
}

/// Bind, serve and unlink the control socket for the whole daemon run.
///
/// # Errors
///
/// Return the error of [`bind`] or [`serve`].
pub async fn run(
    shared: Arc<Shared>,
    path: &Path,
    shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let bound = bind(path).await.map_err(io::Error::other)?;
    shared.set_owner_uid(bound.owner_uid());
    let result = serve(bound.clone(), Arc::clone(&shared), shutdown).await;
    if let Err(error) = bound.unlink_if_ours() {
        tracing::warn!(%error, "cannot unlink the control socket");
    }
    result
}

/// Build the control router for one accepted owner uid.
fn router(owner: u32, shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/v1/status", get(get_status))
        .with_state(shared)
        .layer(middleware::from_fn_with_state(owner, peer_check))
}

/// Answer `GET /v1/status` from the published snapshot.
async fn get_status(State(shared): State<Arc<Shared>>) -> Json<Value> {
    Json(status_body(&shared.status_snapshot()))
}

/// Reject a connection from a uid other than the daemon's own uid.
#[expect(
    clippy::too_many_arguments,
    reason = "an axum middleware takes the state, the peer, the request and the next handler"
)]
async fn peer_check(
    State(owner): State<u32>,
    ConnectInfo(peer): ConnectInfo<PeerCred>,
    request: Request,
    next: Next,
) -> Response {
    if peer_allowed(peer.0, owner) {
        return next.run(request).await;
    }
    tracing::warn!(
        peer_uid = peer.0,
        owner_uid = owner,
        "a control request came from a foreign uid"
    );
    (
        StatusCode::FORBIDDEN,
        [(header::CONTENT_TYPE, "application/json")],
        error_body(
            ErrorType::Forbidden,
            "the control socket rejects a foreign uid",
            None,
        ),
    )
        .into_response()
}

/// Return whether one peer uid may use the control socket.
pub(crate) fn peer_allowed(peer: Option<u32>, owner: u32) -> bool {
    peer == Some(owner)
}

/// Hold the uid that the kernel reported for one accepted connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PeerCred(Option<u32>);

impl Connected<IncomingStream<'_, TokioUnixListener>> for PeerCred {
    fn connect_info(stream: IncomingStream<'_, TokioUnixListener>) -> Self {
        Self(stream.io().peer_cred().ok().map(|cred| cred.uid()))
    }
}

/// Await the shutdown signal, including one that fired before the wait.
async fn wait_for_shutdown(shutdown: &mut watch::Receiver<bool>) {
    loop {
        if *shutdown.borrow_and_update() {
            return;
        }
        if shutdown.changed().await.is_err() {
            return;
        }
    }
}

/// Select one error type of the control error envelope.
#[expect(
    dead_code,
    reason = "the config, check, reboot and stop handlers use the rest of the vocabulary"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErrorType {
    /// Report a rejected body or value.
    Validation,
    /// Report a cycle that already runs.
    Busy,
    /// Report the reboot cap.
    Cap,
    /// Report a modem failure.
    Modem,
    /// Report an unexpected daemon failure.
    Internal,
    /// Report a request from a foreign uid.
    Forbidden,
}

impl ErrorType {
    /// Return the literal of one error type.
    const fn as_str(self) -> &'static str {
        match self {
            Self::Validation => "validation",
            Self::Busy => "busy",
            Self::Cap => "cap",
            Self::Modem => "modem",
            Self::Internal => "internal",
            Self::Forbidden => "forbidden",
        }
    }
}

/// Build the ASCII-escaped `{"error":{…}}` envelope of one control error.
fn error_body(kind: ErrorType, message: &str, field: Option<&str>) -> String {
    let mut error = Map::new();
    error.insert("type".to_owned(), Value::String(kind.as_str().to_owned()));
    error.insert("message".to_owned(), Value::String(message.to_owned()));
    if let Some(field) = field {
        error.insert("field".to_owned(), Value::String(field.to_owned()));
    }
    let envelope = json!({ "error": Value::Object(error) });
    escape_non_ascii(&envelope.to_string())
}

/// Escape every non-ASCII scalar of one compact JSON text as `\uXXXX`.
fn escape_non_ascii(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii() {
            escaped.push(character);
        } else {
            push_escaped_character(&mut escaped, character);
        }
    }
    escaped
}

/// Append the ASCII escape of one non-ASCII scalar.
fn push_escaped_character(out: &mut String, character: char) {
    let scalar = u32::from(character);
    if scalar <= 0xFFFF {
        push_hex_unit(out, scalar);
        return;
    }
    let offset = scalar - 0x1_0000;
    push_hex_unit(out, 0xD800 + ((offset >> 10) & 0x3FF));
    push_hex_unit(out, 0xDC00 + (offset & 0x3FF));
}

/// Append one `\uXXXX` escape in lower-case hexadecimal.
fn push_hex_unit(out: &mut String, unit: u32) {
    let _ = write!(out, "\\u{unit:04x}");
}

#[cfg(test)]
mod tests;
