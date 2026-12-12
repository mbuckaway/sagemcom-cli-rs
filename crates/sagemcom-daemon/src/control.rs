// SPDX-License-Identifier: MIT

//! Serve the control plane over a local Unix-domain socket.
//!
//! [`bind`] validates the parent directory, clears a stale socket, binds,
//! restricts the socket to mode 0600 and records its `(uid, dev, ino)` identity.
//! [`serve`] answers the router over the bound listener and drains inside
//! [`SERVE_DRAIN`] after the shutdown signal. The caller unlinks the socket with
//! [`BoundControl::unlink_if_ours`] when it stops.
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
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use axum::extract::connect_info::Connected;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::serve::IncomingStream;
use axum::{Json, Router};
use sagemcom_config::Config;
use sagemcom_config::paths::MAX_SOCKET_PATH;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::net::{UnixListener as TokioUnixListener, UnixStream};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::config;
use crate::state::{CycleOrigin, RebootReason, Shared, check_body, policy_config, status_body};

/// Set the seconds that a graceful shutdown may drain before the server stops.
pub const SERVE_DRAIN: Duration = Duration::from_secs(2);

/// Set the seconds that the live-socket probe may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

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
    /// Hold the bound listener in a slot that serving takes once.
    listener: Arc<Mutex<Option<UnixListener>>>,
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
    ///
    /// The std listener is taken out of its slot, so no other handle keeps the
    /// socket in `LISTEN` while the server drains.
    fn tokio_listener(&self) -> io::Result<TokioUnixListener> {
        let listener = take_listener(&self.listener)?;
        listener.set_nonblocking(true)?;
        TokioUnixListener::from_std(listener)
    }
}

/// Take the bound std listener out of its shared slot.
#[expect(clippy::expect_used, reason = "a poisoned lock is a bug")]
fn take_listener(listener: &Mutex<Option<UnixListener>>) -> io::Result<UnixListener> {
    listener
        .lock()
        .expect("the control listener lock is not poisoned")
        .take()
        .ok_or_else(|| io::Error::other("the control listener was already taken"))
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
        Ok(Err(error)) if error.kind() == io::ErrorKind::ConnectionRefused => {
            remove_stale_socket(path)
        }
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

/// Unlink one path only when a fresh look still shows a socket.
///
/// The probe and the unlink are separate system calls, so another process may
/// have replaced the stale socket in between; a fresh `symlink_metadata` keeps
/// the unlink from following a path that changed under it.
fn remove_stale_socket(path: &Path) -> Result<(), ControlError> {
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
        return Ok(());
    }
    fs::remove_file(path).map_err(|source| ControlError::Unlink {
        path: path.to_path_buf(),
        source,
    })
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
///
/// The path is checked with `symlink_metadata` before the mode change and again
/// before the identity is captured, so a path that stopped naming our socket is
/// refused rather than chmodded or recorded.
fn finish_bind(listener: UnixListener, path: &Path) -> Result<BoundControl, ControlError> {
    require_socket(path)?;
    let restrict = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    if let Err(source) = restrict {
        remove_best_effort(path);
        return Err(ControlError::Permissions {
            path: path.to_path_buf(),
            source,
        });
    }
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_socket() => metadata,
        Ok(_) => {
            return Err(ControlError::NotASocket {
                path: path.to_path_buf(),
            });
        }
        Err(source) => {
            remove_best_effort(path);
            return Err(ControlError::Metadata {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    Ok(BoundControl {
        listener: Arc::new(Mutex::new(Some(listener))),
        path: path.to_path_buf(),
        uid: metadata.uid(),
        dev: metadata.dev(),
        ino: metadata.ino(),
    })
}

/// Require one path to name a Unix socket without following a symlink.
fn require_socket(path: &Path) -> Result<(), ControlError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_socket() => Ok(()),
        Ok(_) => Err(ControlError::NotASocket {
            path: path.to_path_buf(),
        }),
        Err(source) => Err(ControlError::Metadata {
            path: path.to_path_buf(),
            source,
        }),
    }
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
    let listener = bound.tokio_listener()?;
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

/// Build the control router for one accepted owner uid.
fn router(owner: u32, shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/v1/status", get(get_status))
        .route("/v1/config", get(get_config))
        .route("/v1/reload", post(post_reload))
        .route("/v1/check", post(post_check))
        .route("/v1/reboot", post(post_reboot))
        .route("/v1/stop", post(post_stop))
        .with_state(shared)
        .layer(middleware::from_fn_with_state(owner, peer_check))
}

/// Answer `GET /v1/status` from the published snapshot.
async fn get_status(State(shared): State<Arc<Shared>>) -> Json<Value> {
    Json(status_body(&shared.status_snapshot()))
}

/// Answer `GET /v1/config` with the redacted effective configuration.
async fn get_config(State(shared): State<Arc<Shared>>) -> Json<Value> {
    Json(config_view(&shared.config()))
}

/// Build the redacted `GET /v1/config` view of one configuration.
///
/// The password is replaced by `***`. The view is built field by field, so no
/// code path can serialize [`Config`] and leak the secret.
pub(crate) fn config_view(config: &Config) -> Value {
    json!({
        "schema_version": config.schema_version,
        "modem": {
            "host": config.modem.host,
            "port": config.modem.port,
            "user": config.modem.user,
            "password": "***",
            "protocol": config.modem.protocol,
        },
        "connection": {
            "timeout_secs": config.connection.timeout_secs,
            "min_request_interval_ms": config.connection.min_request_interval_ms,
            "ca_cert": config.connection.ca_cert,
            "verify_tls": config.connection.verify_tls,
            "saltrouter_compat": config.connection.saltrouter_compat,
        },
        "output": {
            "format": config.output.format,
        },
        "daemon": {
            "interval_secs": config.daemon.interval_secs,
            "probe_timeout_secs": config.daemon.probe_timeout_secs,
            "failure_threshold": config.daemon.failure_threshold,
            "reboot_cooldown_secs": config.daemon.reboot_cooldown_secs,
            "max_reboots_per_run": config.daemon.max_reboots_per_run,
            "stuck_modem_cooldown_secs": config.daemon.stuck_modem_cooldown_secs,
            "scheduled_reboot_secs": config.daemon.scheduled_reboot_secs,
            "scheduled_reboot_weekday": config.daemon.scheduled_reboot_weekday,
            "scheduled_reboot_time": config.daemon.scheduled_reboot_time,
            "schedule_timezone": config.daemon.schedule_timezone,
            "interface": config.daemon.interface,
            "require_local_network_grant": config.daemon.require_local_network_grant,
        },
        "probes": {
            "sites": config.probes.sites,
        },
        "control": {
            "socket_path": config.control.socket_path,
        },
        "logging": {
            "file": config.logging.file,
            "filter": config.logging.filter,
            "max_bytes": config.logging.max_bytes,
            "max_files": config.logging.max_files,
        },
    })
}

/// Re-read the configuration file and swap the live configuration in.
///
/// The body is ignored: the file is the only writer path. The read, parse and
/// validation run on the blocking pool, and the live configuration changes only
/// after the new file loads, so a rejected reload leaves the running daemon
/// untouched. The response names the fields that need a restart; every other
/// change applies live because the loop re-reads the configuration.
async fn post_reload(State(shared): State<Arc<Shared>>) -> Result<Json<Value>, ApiFailure> {
    let _guard = shared.config_lock().lock().await;
    let path = shared.config_path().to_path_buf();
    if path.as_os_str().is_empty() {
        return Err(ApiFailure::internal("the daemon has no configuration path"));
    }
    let previous = shared.config();
    let updated =
        tokio::task::spawn_blocking(move || config::reload_config(&path, &config::process_env))
            .await
            .map_err(|error| {
                ApiFailure::internal(format!("the config reload task failed: {error}"))
            })??;
    let restart = config::restart_required(&previous, &updated);
    shared.replace_config(updated.clone());
    let fields = restart.join(",");
    tracing::info!(fields = %fields, "the configuration was reloaded");
    Ok(Json(json!({
        "config": config_view(&updated),
        "restart_required": restart,
    })))
}

/// Take the cycle lock, then refuse a quarantine that began while it waited.
///
/// Each handler checks [`Shared::is_stuck`] before the lock, so a cycle can
/// finish and quarantine the modem in between. The check after the lock closes
/// that window, and every stuck declaration is taken under the same lock.
fn take_cycle_lock(shared: &Shared) -> Result<tokio::sync::MutexGuard<'_, ()>, ApiFailure> {
    let guard = shared.cycle_lock().try_lock().map_err(|_| {
        tracing::info!(
            outcome = %"refused",
            reason = %"busy",
            "a control action was refused"
        );
        ApiFailure::Busy
    })?;
    if shared.is_stuck() {
        tracing::info!(
            outcome = %"refused",
            reason = %"stuck",
            "a control action was refused"
        );
        return Err(ApiFailure::Stuck);
    }
    Ok(guard)
}

/// Run one check cycle and return its report.
///
/// A stuck modem refuses the check with a 409 before any modem I/O, and the
/// check repeats after the cycle lock is taken. A cycle that another request
/// already runs is a 409. A cycle that needs a re-login, or that a modem or
/// WAN transport failure stopped, is a 502. A completed cycle returns 200 even
/// when its report says the check failed.
async fn post_check(State(shared): State<Arc<Shared>>) -> Result<Json<Value>, ApiFailure> {
    tracing::info!("a manual check was requested");
    if shared.is_stuck() {
        tracing::info!(
            outcome = %"refused",
            reason = %"stuck",
            "the manual check was refused"
        );
        return Err(ApiFailure::Stuck);
    }
    let guard = take_cycle_lock(&shared)?;
    let run = shared.run_cycle(CycleOrigin::Manual).await;
    drop(guard);
    let ok = run.report.as_ref().is_some_and(|report| report.ok);
    tracing::info!(
        ok = ok,
        relogin = run.relogin,
        aborted = run.aborted,
        "the manual check finished"
    );
    if run.relogin || run.aborted {
        return Err(ApiFailure::modem(
            "the check stopped on a modem or WAN failure",
        ));
    }
    match run.report {
        Some(report) => Ok(Json(check_body(&report))),
        None => Err(ApiFailure::internal("the check completed without a report")),
    }
}

/// Reboot the modem after an explicit confirmation.
///
/// The body must be exactly `{"confirm": true}`. A stuck modem refuses the
/// request with a 409 before any modem I/O, and the refusal repeats after the
/// cycle lock is taken. A running cycle makes the request 409 `busy`, and a
/// reached rolling cap makes it 409 `cap` before any call. On an allowed call
/// the attempt is recorded before the modem call, so a failed request is never
/// retried (`DESIGN.md` §10.2-§10.3, §11.2).
async fn post_reboot(
    State(shared): State<Arc<Shared>>,
    body: Result<Json<RebootRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), ApiFailure> {
    let Json(request) = body.map_err(|rejection| rejection_failure(&rejection))?;
    if !request.confirm {
        tracing::info!(
            outcome = %"refused",
            reason = %"validation",
            "the manual reboot was refused"
        );
        return Err(ApiFailure::validation(
            "confirm must be true",
            Some("confirm"),
        ));
    }
    if shared.is_stuck() {
        tracing::info!(
            outcome = %"refused",
            reason = %"stuck",
            "the manual reboot was refused"
        );
        return Err(ApiFailure::Stuck);
    }
    let _guard = take_cycle_lock(&shared)?;
    let values = policy_config(&shared.config());
    let now = Instant::now();
    let allowed = shared.policy().request_manual(now, &values);
    if !allowed {
        tracing::info!(
            outcome = %"refused",
            reason = %"cap",
            "the manual reboot was refused"
        );
        return Err(ApiFailure::Cap);
    }
    run_manual_reboot(&shared, now).await?;
    Ok((StatusCode::ACCEPTED, Json(json!({"accepted": true}))))
}

/// Run one accepted manual reboot and log both ends of it.
async fn run_manual_reboot(shared: &Shared, now: Instant) -> Result<(), ApiFailure> {
    let reboots = shared.policy().reboot_count(now);
    tracing::info!(reason = %"manual", reboots = reboots, "rebooting the modem");
    let at = SystemTime::now();
    let result = {
        let mut client = shared.client().lock().await;
        client.reboot().await
    };
    shared.record_last_reboot(at, RebootReason::Manual);
    match result {
        Ok(()) => {
            shared.defer_scheduled_reboot(now);
            tracing::info!(
                reason = %"manual",
                outcome = %"accepted",
                "the manual reboot was accepted"
            );
            Ok(())
        }
        Err(error) => {
            tracing::error!(%error, "a manual reboot request failed; it is not retried");
            tracing::info!(
                reason = %"manual",
                outcome = %"failed",
                "the manual reboot request failed"
            );
            Err(ApiFailure::modem(format!(
                "the modem did not accept the reboot: {error}"
            )))
        }
    }
}

/// Ask the daemon to stop through the same channel as SIGTERM and SIGINT.
///
/// Axum's graceful shutdown finishes the in-flight response before it drains,
/// so the caller reads `{"stopping":true}` and the socket is unlinked after.
async fn post_stop(State(shared): State<Arc<Shared>>) -> Json<Value> {
    tracing::info!("a stop was requested");
    shared.request_shutdown();
    Json(json!({"stopping": true}))
}

/// Report why a reboot request may not run.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RebootRequest {
    /// Set the operator's explicit confirmation.
    confirm: bool,
}

/// Map a request-body rejection to the 400 validation envelope.
fn rejection_failure(rejection: &JsonRejection) -> ApiFailure {
    ApiFailure::validation(rejection.body_text(), None)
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

/// Report one rejected control request as the documented error envelope.
#[derive(Debug)]
enum ApiFailure {
    /// Report a rejected body or value.
    Validation {
        /// Set the message.
        message: String,
        /// Set the JSON path that the source named, if any.
        field: Option<String>,
    },
    /// Report a cycle that already runs.
    Busy,
    /// Report the reboot cap.
    Cap,
    /// Report a modem that is quarantined as stuck.
    Stuck,
    /// Report a modem failure.
    Modem(String),
    /// Report an unexpected daemon failure.
    Internal(String),
}

impl ApiFailure {
    /// Build a validation failure with an optional field path.
    fn validation(message: impl Into<String>, field: Option<&str>) -> Self {
        Self::Validation {
            message: message.into(),
            field: field.map(str::to_owned),
        }
    }

    /// Build an internal failure from one error.
    fn internal(error: impl std::fmt::Display) -> Self {
        Self::Internal(error.to_string())
    }

    /// Build a modem failure with one message.
    fn modem(message: impl Into<String>) -> Self {
        Self::Modem(message.into())
    }

    /// Return the status code of one failure.
    const fn status(&self) -> StatusCode {
        match self {
            Self::Validation { .. } => StatusCode::BAD_REQUEST,
            Self::Busy | Self::Cap | Self::Stuck => StatusCode::CONFLICT,
            Self::Modem(_) => StatusCode::BAD_GATEWAY,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// Return the envelope type of one failure.
    const fn kind(&self) -> ErrorType {
        match self {
            Self::Validation { .. } => ErrorType::Validation,
            Self::Busy => ErrorType::Busy,
            Self::Cap => ErrorType::Cap,
            Self::Stuck => ErrorType::Stuck,
            Self::Modem(_) => ErrorType::Modem,
            Self::Internal(_) => ErrorType::Internal,
        }
    }

    /// Return the message of one failure.
    fn message(&self) -> &str {
        match self {
            Self::Busy => "a cycle is already running",
            Self::Cap => "the rolling reboot cap is reached",
            Self::Stuck => "the modem API is stuck; power-cycle it or wait for the stuck cooldown",
            Self::Validation { message, .. } | Self::Modem(message) | Self::Internal(message) => {
                message
            }
        }
    }

    /// Return the field path of one failure, when the source named one.
    fn field(&self) -> Option<&str> {
        match self {
            Self::Validation { field, .. } => field.as_deref(),
            Self::Busy | Self::Cap | Self::Stuck | Self::Modem(_) | Self::Internal(_) => None,
        }
    }

    /// Build the ASCII-escaped body of one failure.
    fn body(&self) -> String {
        error_body(self.kind(), self.message(), self.field())
    }
}

impl From<config::ConfigError> for ApiFailure {
    fn from(error: config::ConfigError) -> Self {
        Self::validation(error.to_string(), None)
    }
}

impl IntoResponse for ApiFailure {
    fn into_response(self) -> Response {
        (
            self.status(),
            [(header::CONTENT_TYPE, "application/json")],
            self.body(),
        )
            .into_response()
    }
}

/// Select one error type of the control error envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErrorType {
    /// Report a rejected body or value.
    Validation,
    /// Report a cycle that already runs.
    Busy,
    /// Report the reboot cap.
    Cap,
    /// Report a modem that is quarantined as stuck.
    Stuck,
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
            Self::Stuck => "stuck",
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
#[expect(clippy::expect_used, reason = "a String write cannot fail")]
fn push_hex_unit(out: &mut String, unit: u32) {
    write!(out, "\\u{unit:04x}").expect("a String write cannot fail");
}

#[cfg(test)]
mod tests;
