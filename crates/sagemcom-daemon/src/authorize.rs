// SPDX-License-Identifier: MIT

//! Grant macOS Local Network access through the daemon app bundle.
//!
//! The hidden `--authorize-local-network` mode probes `modem.host:modem.port`
//! for up to 90 seconds and writes `local-network-grant` on the first success.
//! The `authorize` subcommand launches the installed bundle with `open -W` and
//! then checks that marker. Linux needs no grant.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sagemcom_config::paths::Platform;

use crate::cli::{Cli, ExitStatus, RunContext};
use crate::config::{self, ConfigError};

/// Set the marker file name that the grant writes.
const MARKER_NAME: &str = "local-network-grant";
/// Set the mode of the data directory.
const DATA_DIR_MODE: u32 = 0o700;
/// Set the mode of the grant marker.
const MARKER_MODE: u32 = 0o600;
/// Set the longest age of a grant marker, in seconds.
const MAX_GRANT_AGE_SECS: i64 = 120;
/// Set the wait between two probes.
const RETRY_INTERVAL: Duration = Duration::from_secs(2);
/// Set the longest wait for the modem to answer.
const RETRY_BUDGET: Duration = Duration::from_secs(90);

/// Report a successful grant.
pub(crate) const GRANT_MESSAGE: &str = "local network access granted";
/// Report that the modem never answered.
pub(crate) const TIMEOUT_MESSAGE: &str =
    "error: the modem did not answer; approve the Local Network prompt for sagemcom-daemon";
/// Report that Linux needs no grant.
pub(crate) const NOT_REQUIRED_MESSAGE: &str =
    "local network access is not required on this platform";
/// Report that the package installed no app bundle.
pub(crate) const NO_BUNDLE_MESSAGE: &str =
    "error: no sagemcom-daemon.app bundle is installed; install the package first";
/// Report a grant that the operator did not allow.
pub(crate) const DENIED_MESSAGE: &str = "error: Local Network access was not granted; enable Sagemcom Daemon in System Settings → Privacy & Security → Local Network, then run sagemcom-daemon start";
/// Prefix the report of an app bundle that did not launch.
pub(crate) const LAUNCH_FAILED_PREFIX: &str =
    "error: could not launch the sagemcom-daemon app bundle: ";

/// Report the outcome of one `authorize` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AuthorizeOutcome {
    /// Report that this platform needs no grant.
    NotRequired,
    /// Report that no app bundle is installed.
    NoBundle,
    /// Report that a fresh grant marker exists.
    Granted,
    /// Report that the operator did not allow the grant.
    Denied,
    /// Report that the app bundle could not launch.
    LaunchFailed {
        /// Set the operating-system message.
        message: String,
    },
}

/// Report a failed authorization setup.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum AuthorizeError {
    /// Report that no configuration path can be resolved.
    #[error("cannot resolve the config path: set --config or HOME")]
    ConfigPath,
    /// Report a configuration that cannot be loaded or validated.
    #[error("cannot load the configuration: {message}")]
    Config {
        /// Set the configuration error message.
        message: String,
    },
    /// Report a data directory that cannot be created.
    #[error("cannot create {path}: {message}")]
    CreateDir {
        /// Set the directory path.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
    /// Report a grant marker that cannot be written.
    #[error("cannot write {path}: {message}")]
    Write {
        /// Set the marker path.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
    /// Report a grant marker that cannot be removed.
    #[error("cannot remove {path}: {message}")]
    Remove {
        /// Set the marker path.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
    /// Report a config path that cannot be resolved against the working directory.
    #[error("{message}")]
    Path {
        /// Set the operating-system message.
        message: String,
    },
}

impl AuthorizeError {
    /// Return the exit status that this error reports.
    #[must_use]
    pub(crate) fn status(&self) -> ExitStatus {
        match self {
            Self::ConfigPath | Self::Config { .. } | Self::Path { .. } => ExitStatus::Usage,
            Self::CreateDir { .. } | Self::Write { .. } | Self::Remove { .. } => {
                ExitStatus::Failure
            }
        }
    }
}

/// Report whether the probe loop succeeded or ran out of time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GrantOutcome {
    /// Report that the modem accepted a connection.
    Granted,
    /// Report that the retry budget ended.
    TimedOut,
}

/// Set the retry interval and the retry budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RetryPolicy {
    /// Set the wait between two probes.
    interval: Duration,
    /// Set the longest wait for the modem to answer.
    budget: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            interval: RETRY_INTERVAL,
            budget: RETRY_BUDGET,
        }
    }
}

/// Hold the modem address that one probe targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProbeTarget<'a> {
    /// Set the modem host.
    host: &'a str,
    /// Set the modem port.
    port: u16,
    /// Set the connect timeout.
    timeout: Duration,
}

/// Hold the seams that the hidden mode injects.
struct Grant<'a> {
    /// Set the retry policy.
    policy: RetryPolicy,
    /// Return whether one TCP connection succeeds.
    probe: &'a dyn Fn(&str, u16, Duration) -> bool,
    /// Wait between two probes.
    sleep: &'a dyn Fn(Duration),
    /// Return the current Unix epoch seconds.
    now: &'a dyn Fn() -> i64,
    /// Return the wall time elapsed since the probe loop started.
    elapsed: &'a dyn Fn() -> Duration,
}

/// Hold the inputs of one `authorize` command.
pub(crate) struct AuthorizeInputs<'a> {
    /// Set the running binary path.
    pub(crate) exe: &'a Path,
    /// Set the resolved config flag.
    pub(crate) config: Option<&'a Path>,
    /// Look up one environment value.
    pub(crate) env: &'a dyn Fn(&str) -> Option<String>,
    /// Run one child process.
    pub(crate) run: &'a dyn Fn(&[&str]) -> io::Result<()>,
}

/// Run the hidden Local Network authorization mode.
///
/// # Errors
///
/// Return the error of a write to stdout or stderr.
pub fn run(
    cli: &Cli,
    context: &mut RunContext<'_>,
    runtime: &tokio::runtime::Runtime,
) -> io::Result<ExitStatus> {
    let probe = |host: &str, port: u16, timeout: Duration| {
        runtime.block_on(crate::probes::tcp_reachable(host, port, timeout))
    };
    let start = std::time::Instant::now();
    let elapsed = move || start.elapsed();
    let grant = Grant {
        policy: RetryPolicy::default(),
        probe: &probe,
        sleep: &std::thread::sleep,
        now: &unix_now,
        elapsed: &elapsed,
    };
    run_with(cli, context, &grant)
}

/// Run the hidden mode with an injected probe and clock.
fn run_with(cli: &Cli, context: &mut RunContext<'_>, grant: &Grant<'_>) -> io::Result<ExitStatus> {
    let Some(path) = config::resolve_config_path(cli.config.as_deref(), context.env) else {
        writeln!(
            context.stderr,
            "error: cannot resolve the config path: set --config or HOME"
        )?;
        return Ok(ExitStatus::Usage);
    };
    let loaded = match config::load_config(&path) {
        Ok(loaded) => loaded,
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            return Ok(ExitStatus::Usage);
        }
    };
    if let Err(error) = loaded.config.validate() {
        writeln!(context.stderr, "error: {error}")?;
        return Ok(ExitStatus::Usage);
    }
    let data_dir = data_directory(&loaded.config.control.socket_path);
    if let Err(error) = ensure_data_dir(&data_dir) {
        writeln!(context.stderr, "error: {error}")?;
        return Ok(error.status());
    }
    let target = ProbeTarget {
        host: &loaded.config.modem.host,
        port: modem_port(loaded.config.modem.port),
        timeout: probe_timeout(loaded.config.daemon.probe_timeout_secs),
    };
    match await_grant(&target, grant) {
        GrantOutcome::Granted => write_granted(&data_dir, context, grant),
        GrantOutcome::TimedOut => {
            writeln!(context.stderr, "{TIMEOUT_MESSAGE}")?;
            Ok(ExitStatus::Network)
        }
    }
}

/// Write the marker and report success.
fn write_granted(
    data_dir: &Path,
    context: &mut RunContext<'_>,
    grant: &Grant<'_>,
) -> io::Result<ExitStatus> {
    if let Err(error) = write_marker(data_dir, (grant.now)()) {
        writeln!(context.stderr, "error: {error}")?;
        return Ok(error.status());
    }
    writeln!(context.stdout, "{GRANT_MESSAGE}")?;
    Ok(ExitStatus::Success)
}

/// Retry one probe until it succeeds or the budget ends.
#[must_use]
fn await_grant(target: &ProbeTarget<'_>, grant: &Grant<'_>) -> GrantOutcome {
    loop {
        if (grant.probe)(target.host, target.port, target.timeout) {
            return GrantOutcome::Granted;
        }
        // Count the probe time too, so a slow probe cannot stretch the budget.
        let waited = (grant.elapsed)();
        if waited >= grant.policy.budget {
            return GrantOutcome::TimedOut;
        }
        let step = grant
            .policy
            .interval
            .min(grant.policy.budget.saturating_sub(waited));
        if step.is_zero() {
            return GrantOutcome::TimedOut;
        }
        (grant.sleep)(step);
    }
}

/// Run the `authorize` command for one platform and running binary.
pub(crate) fn subcommand(
    platform: Platform,
    inputs: &AuthorizeInputs<'_>,
) -> Result<AuthorizeOutcome, AuthorizeError> {
    subcommand_with(platform, inputs, &unix_now)
}

/// Run the `authorize` command with an injected clock.
fn subcommand_with(
    platform: Platform,
    inputs: &AuthorizeInputs<'_>,
    now: &dyn Fn() -> i64,
) -> Result<AuthorizeOutcome, AuthorizeError> {
    if platform == Platform::Linux {
        return Ok(AuthorizeOutcome::NotRequired);
    }
    let Some(bundle) = crate::service::resolve_bundle(inputs.exe, inputs.env) else {
        return Ok(AuthorizeOutcome::NoBundle);
    };
    let Some(config_path) = config::resolve_config_path(inputs.config, inputs.env) else {
        return Err(AuthorizeError::ConfigPath);
    };
    let loaded = config::load_config(&config_path).map_err(|error| config_error(&error))?;
    loaded
        .config
        .validate()
        .map_err(|error| config_error(&error))?;
    let data_dir = data_directory(&loaded.config.control.socket_path);
    // Drop a stale marker so only the app that this command launches can grant.
    remove_marker(&data_dir)?;
    let config_path =
        crate::service::absolute_config(config_path).map_err(|error| AuthorizeError::Path {
            message: error.to_string(),
        })?;
    let bundle_text = bundle.to_string_lossy().into_owned();
    let config_text = config_path.to_string_lossy().into_owned();
    let args = [
        "open",
        "-n",
        "-W",
        bundle_text.as_str(),
        "--args",
        "--authorize-local-network",
        "--config",
        config_text.as_str(),
    ];
    // Capture the launch instant before `open`, so a marker from an earlier
    // attempt can never pass the freshness check.
    let launch = now();
    if let Err(error) = (inputs.run)(&args) {
        return Ok(AuthorizeOutcome::LaunchFailed {
            message: error.to_string(),
        });
    }
    match read_marker(&data_dir) {
        Some(stamp) if stamp >= launch && grant_is_fresh(stamp, now()) => {
            Ok(AuthorizeOutcome::Granted)
        }
        _ => Ok(AuthorizeOutcome::Denied),
    }
}

/// Map one configuration error to the authorize error.
fn config_error(error: &ConfigError) -> AuthorizeError {
    AuthorizeError::Config {
        message: error.to_string(),
    }
}

/// Return the data directory beside one control socket.
#[must_use]
fn data_directory(socket_path: &Path) -> PathBuf {
    socket_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Create the data directory with mode 0700 when it is missing.
fn ensure_data_dir(dir: &Path) -> Result<(), AuthorizeError> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(DATA_DIR_MODE)
        .create(dir)
        .map_err(|error| AuthorizeError::CreateDir {
            path: dir.to_path_buf(),
            message: error.to_string(),
        })
}

/// Write the grant marker with mode 0600.
fn write_marker(dir: &Path, epoch_secs: i64) -> Result<(), AuthorizeError> {
    let path = dir.join(MARKER_NAME);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(MARKER_MODE)
        .open(&path)
        .map_err(|error| write_error(&path, &error))?;
    writeln!(file, "{epoch_secs}").map_err(|error| write_error(&path, &error))?;
    file.set_permissions(fs::Permissions::from_mode(MARKER_MODE))
        .map_err(|error| write_error(&path, &error))
}

/// Build one marker write error.
fn write_error(path: &Path, error: &io::Error) -> AuthorizeError {
    AuthorizeError::Write {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}

/// Read the marker timestamp, or return `None` when it is absent or invalid.
#[must_use]
fn read_marker(dir: &Path) -> Option<i64> {
    let text = fs::read_to_string(dir.join(MARKER_NAME)).ok()?;
    text.trim().parse::<i64>().ok()
}

/// Return whether the marker is not in the future and at most two minutes old.
#[must_use]
fn grant_is_fresh(stamp: i64, now: i64) -> bool {
    stamp <= now && now.saturating_sub(stamp) <= MAX_GRANT_AGE_SECS
}

/// Remove the grant marker, and treat an absent marker as success.
fn remove_marker(dir: &Path) -> Result<(), AuthorizeError> {
    let path = dir.join(MARKER_NAME);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AuthorizeError::Remove {
            path,
            message: error.to_string(),
        }),
    }
}

/// Return the current Unix epoch seconds.
#[must_use]
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

/// Return the configured modem port.
fn modem_port(port: i64) -> u16 {
    // `DaemonConfig::validate` bounds the port to 1..=65535.
    u16::try_from(port).unwrap_or_default()
}

/// Return the configured probe timeout.
fn probe_timeout(secs: i64) -> Duration {
    // `DaemonConfig::validate` requires a positive value.
    Duration::from_secs(u64::try_from(secs).unwrap_or(1))
}

#[cfg(test)]
mod tests;
