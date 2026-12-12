// SPDX-License-Identifier: MIT

//! Read and check the macOS Local Network grant record.
//!
//! The daemon's `authorize` command writes the record after the app bundle
//! reaches the modem. The daemon checks it at startup, and the CLI's `config
//! doctor` reuses the same reader. The record names the bundle that earned it,
//! so a record from another bundle or another path is refused. The record
//! proves that the permission step ran on this machine. It cannot prove that
//! the permission is active, because Apple exposes no API for that.

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::Config;
use crate::paths::Platform;

/// Set the file name of the Local Network grant record.
pub const RECORD_NAME: &str = "local-network-grant";
/// Set the bundle identifier that macOS records for the daemon.
pub const BUNDLE_ID: &str = "ca.buckaway.sagemcom-daemon";
/// Set the record version tag.
const VERSION_TAG: &str = "v1";
/// Set the sentence that explains what the record proves.
const PROOF_NOTE: &str = "The record proves that the permission step ran on this machine. It does \
                          not prove that the permission is active, because Apple exposes no API \
                          for that.";

/// Hold the bundle that earned a Local Network grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleIdentity {
    /// Set the bundle identifier.
    pub id: String,
    /// Set the canonical bundle path.
    pub path: PathBuf,
}

/// Hold one parsed grant record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantRecord {
    /// Set the Unix epoch seconds when the grant was written.
    pub epoch_secs: i64,
    /// Set the bundle identifier that earned the grant.
    pub bundle_id: String,
    /// Set the bundle path that earned the grant.
    pub bundle_path: PathBuf,
}

/// Report why a grant record does not parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RecordError {
    /// Report a record that is not valid UTF-8.
    #[error("the record is not valid UTF-8")]
    Utf8,
    /// Report a record whose version tag is not `v1`.
    #[error("the version tag is not v1")]
    Version,
    /// Report a record that does not hold four fields.
    #[error("the record does not hold four fields")]
    Fields,
    /// Report a timestamp that is not an integer.
    #[error("the timestamp is not an integer")]
    Timestamp,
}

impl GrantRecord {
    /// Parse one grant record from its bytes.
    ///
    /// # Errors
    ///
    /// Return [`RecordError::Utf8`] when the bytes are not UTF-8,
    /// [`RecordError::Version`] when the tag is not `v1`,
    /// [`RecordError::Fields`] when a field is missing or empty, and
    /// [`RecordError::Timestamp`] when the timestamp is not an integer.
    pub fn parse(bytes: &[u8]) -> Result<Self, RecordError> {
        let text = std::str::from_utf8(bytes).map_err(|_error| RecordError::Utf8)?;
        let text = text.trim_end_matches(['\r', '\n']);
        let mut fields = text.splitn(4, ' ');
        let version = fields.next().ok_or(RecordError::Fields)?;
        if version != VERSION_TAG {
            return Err(RecordError::Version);
        }
        let epoch = fields.next().ok_or(RecordError::Fields)?;
        let bundle_id = fields.next().ok_or(RecordError::Fields)?;
        let bundle_path = fields.next().ok_or(RecordError::Fields)?;
        if bundle_id.is_empty() || bundle_path.is_empty() {
            return Err(RecordError::Fields);
        }
        let epoch_secs = epoch
            .parse::<i64>()
            .map_err(|_error| RecordError::Timestamp)?;
        Ok(Self {
            epoch_secs,
            bundle_id: bundle_id.to_owned(),
            bundle_path: PathBuf::from(bundle_path),
        })
    }

    /// Render one grant record without a newline.
    #[must_use]
    pub fn render(&self) -> String {
        format!(
            "{VERSION_TAG} {} {} {}",
            self.epoch_secs,
            self.bundle_id,
            self.bundle_path.display()
        )
    }
}

/// Report the result of the startup grant check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantStatus {
    /// Report that the platform or the configuration needs no grant.
    NotRequired,
    /// Report that the running bundle holds a matching grant record.
    Allowed,
}

/// Report why the grant check refuses startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantError {
    /// Report a source build that has no app bundle.
    NoBundle,
    /// Report a record that does not exist.
    Missing {
        /// Set the record path.
        path: PathBuf,
    },
    /// Report a record that does not parse.
    Malformed {
        /// Set the record path.
        path: PathBuf,
        /// Set the parser message.
        reason: String,
    },
    /// Report a record that another bundle earned.
    Foreign {
        /// Set the record path.
        path: PathBuf,
        /// Set the bundle identifier that the record names.
        recorded: String,
    },
    /// Report a record that names another bundle path.
    Moved {
        /// Set the record path.
        path: PathBuf,
        /// Set the bundle path that the record names.
        recorded: PathBuf,
        /// Set the running bundle path.
        running: PathBuf,
    },
    /// Report a record that cannot be read.
    Read {
        /// Set the record path.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
}

impl fmt::Display for GrantError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoBundle => formatter.write_str(
                "no sagemcom-daemon.app bundle is installed; install the package first, or set \
                 `daemon.require_local_network_grant = false`",
            ),
            Self::Missing { path } => write!(
                formatter,
                "no local network grant record at {}; run `sagemcom-daemon authorize`. \
                 {PROOF_NOTE}",
                path.display()
            ),
            Self::Malformed { path, reason } => write!(
                formatter,
                "the local network grant record at {} is malformed: {reason}; run \
                 `sagemcom-daemon authorize`. {PROOF_NOTE}",
                path.display()
            ),
            Self::Foreign { path, recorded } => write!(
                formatter,
                "the local network grant record at {} was issued for bundle `{recorded}`, not \
                 `{BUNDLE_ID}`; run `sagemcom-daemon authorize`. {PROOF_NOTE}",
                path.display()
            ),
            Self::Moved {
                path,
                recorded,
                running,
            } => write!(
                formatter,
                "the local network grant record at {} names bundle path {}, not {}; run \
                 `sagemcom-daemon authorize`. {PROOF_NOTE}",
                path.display(),
                recorded.display(),
                running.display()
            ),
            Self::Read { path, message } => write!(
                formatter,
                "cannot read the local network grant record at {}: {message}; run \
                 `sagemcom-daemon authorize`",
                path.display()
            ),
        }
    }
}

impl std::error::Error for GrantError {}

/// Return the data directory beside one control socket.
///
/// The daemon writes the grant record in this directory, and the CLI reads it
/// from the same place.
#[must_use]
pub fn data_directory(socket: &Path) -> PathBuf {
    socket
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Return the grant record path beside one control socket.
#[must_use]
pub fn record_path(socket: &Path) -> PathBuf {
    data_directory(socket).join(RECORD_NAME)
}

/// Read the grant record bytes beside one control socket.
///
/// Return `None` when the record does not exist. The daemon reads the record at
/// startup, and [`check_at`] reads it for the CLI.
///
/// # Errors
///
/// Return [`GrantError::Read`] when the record exists but cannot be read.
pub fn read_record_at(socket: &Path) -> Result<Option<Vec<u8>>, GrantError> {
    let path = record_path(socket);
    match fs::read(&path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(GrantError::Read {
            path,
            message: error.to_string(),
        }),
    }
}

/// Resolve the running app bundle from the binary path and the environment.
///
/// Return `None` for a source build that has no `.app` bundle.
#[must_use]
pub fn bundle_identity(exe: &Path, env: &dyn Fn(&str) -> Option<String>) -> Option<BundleIdentity> {
    let binary = crate::paths::resolve_daemon_binary(exe, env);
    let path = crate::paths::bundle_root(&binary)?;
    let path = path.canonicalize().unwrap_or(path);
    Some(BundleIdentity {
        id: BUNDLE_ID.to_owned(),
        path,
    })
}

/// Check the grant record against the configuration and the running bundle.
///
/// The function is pure: the caller reads the record bytes. It returns
/// [`GrantStatus::NotRequired`] on Linux or when the configuration disables the
/// check.
///
/// # Errors
///
/// Return [`GrantError::NoBundle`] for a source build, and the record refusal
/// when the record is absent, malformed, foreign or moved.
#[expect(
    clippy::too_many_arguments,
    reason = "the pure gate takes the four inputs that the startup path holds"
)]
pub fn evaluate(
    config: &Config,
    platform: Platform,
    bundle: Option<&BundleIdentity>,
    record: Option<&[u8]>,
) -> Result<GrantStatus, GrantError> {
    evaluate_at(
        Path::new(&config.control.socket_path),
        config,
        platform,
        bundle,
        record,
    )
}

/// Check the grant record beside one control socket.
///
/// # Errors
///
/// Return the read error or the refusal of [`evaluate`].
#[expect(
    clippy::too_many_arguments,
    reason = "the CLI check names the socket, the configuration and the bundle"
)]
pub fn check_at(
    socket: &Path,
    config: &Config,
    platform: Platform,
    bundle: Option<&BundleIdentity>,
) -> Result<GrantStatus, GrantError> {
    let record = read_record_at(socket)?;
    evaluate_at(socket, config, platform, bundle, record.as_deref())
}

/// Check the grant record beside one control socket with the bytes in hand.
#[expect(
    clippy::too_many_arguments,
    reason = "the private helper adds the record path to the pure gate inputs"
)]
fn evaluate_at(
    socket: &Path,
    config: &Config,
    platform: Platform,
    bundle: Option<&BundleIdentity>,
    record: Option<&[u8]>,
) -> Result<GrantStatus, GrantError> {
    if platform != Platform::MacOs || !config.daemon.require_local_network_grant {
        return Ok(GrantStatus::NotRequired);
    }
    let Some(bundle) = bundle else {
        return Err(GrantError::NoBundle);
    };
    let path = record_path(socket);
    let Some(bytes) = record else {
        return Err(GrantError::Missing { path });
    };
    let parsed = GrantRecord::parse(bytes).map_err(|error| GrantError::Malformed {
        path: path.clone(),
        reason: error.to_string(),
    })?;
    if parsed.bundle_id != BUNDLE_ID {
        return Err(GrantError::Foreign {
            path,
            recorded: parsed.bundle_id,
        });
    }
    if parsed.bundle_path != bundle.path {
        return Err(GrantError::Moved {
            path,
            recorded: parsed.bundle_path,
            running: bundle.path.clone(),
        });
    }
    Ok(GrantStatus::Allowed)
}

#[cfg(test)]
mod tests;
