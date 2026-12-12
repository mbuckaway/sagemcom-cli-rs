// SPDX-License-Identifier: MIT

//! Own the default paths that each operating system uses.

use std::path::{Path, PathBuf};

/// Set the longest socket path that a Unix-domain address can hold on Linux.
#[cfg(target_os = "linux")]
pub const MAX_SOCKET_PATH: usize = 107;

/// Set the longest socket path that a Unix-domain address can hold on macOS.
#[cfg(not(target_os = "linux"))]
pub const MAX_SOCKET_PATH: usize = 103;

/// Set the environment variable that overrides the daemon binary path.
const BINARY_ENV: &str = "SAGEMCOM_DAEMON_BINARY";
/// Set the app-bundle executable path relative to the binary directory.
const BUNDLE_BINARY: &str =
    "../libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon";

/// Select the operating system that fixes the platform paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// Use the macOS home-directory paths.
    MacOs,
    /// Use the Linux XDG paths.
    Linux,
}

impl Platform {
    /// Return the macOS platform.
    #[cfg(target_os = "macos")]
    #[must_use]
    pub const fn current() -> Self {
        Self::MacOs
    }

    /// Return the Linux platform.
    #[cfg(not(target_os = "macos"))]
    #[must_use]
    pub const fn current() -> Self {
        Self::Linux
    }
}

/// Return the socket path that the platform uses by default.
///
/// macOS returns `<home>/Library/Application Support/sagemcom/daemon.sock`.
/// Linux returns `$XDG_RUNTIME_DIR/sagemcom-daemon.sock` when the variable is
/// set and not empty, else `$HOME/.local/state/sagemcom/daemon.sock`. The
/// function returns `None` when no value supplies a private directory, so the
/// caller reports a configuration error instead of using a world-writable
/// parent.
#[must_use]
pub fn default_socket_path(
    platform: Platform,
    home: Option<&Path>,
    xdg_runtime_dir: Option<&str>,
) -> Option<PathBuf> {
    match platform {
        Platform::MacOs => {
            home.map(|home| home.join("Library/Application Support/sagemcom/daemon.sock"))
        }
        Platform::Linux => {
            let runtime = xdg_runtime_dir
                .filter(|directory| !directory.is_empty())
                .map(|directory| Path::new(directory).join("sagemcom-daemon.sock"));
            runtime.or_else(|| home.map(|home| home.join(".local/state/sagemcom/daemon.sock")))
        }
    }
}

/// Return the log path that the platform uses by default.
///
/// macOS returns `<home>/Library/Logs/sagemcom-daemon.log`. Linux returns
/// `None`, because the journal holds the log there.
#[must_use]
pub fn default_log_path(platform: Platform, home: Option<&Path>) -> Option<PathBuf> {
    match platform {
        Platform::MacOs => home.map(|home| home.join("Library/Logs/sagemcom-daemon.log")),
        Platform::Linux => None,
    }
}

/// Return the daemon binary that the service file should run.
///
/// `$SAGEMCOM_DAEMON_BINARY` wins when it is set and non-empty. Otherwise the
/// app bundle beside the running binary wins when its executable exists, so
/// macOS records a Local Network grant against a bundle identity. A source
/// build without the bundle runs the running binary itself. The returned path
/// is not canonicalized; the caller canonicalizes a binary that exists.
#[must_use]
pub fn resolve_daemon_binary(exe: &Path, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    if let Some(path) = env(BINARY_ENV).filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    if let Some(parent) = exe.parent() {
        let candidate = parent.join(BUNDLE_BINARY);
        if candidate.is_file() {
            return candidate;
        }
    }
    exe.to_path_buf()
}

/// Return the `.app` ancestor of a binary under `Contents/MacOS`.
///
/// Return `None` for a binary that does not sit at
/// `<bundle>.app/Contents/MacOS/<name>`.
#[must_use]
pub fn bundle_root(binary: &Path) -> Option<PathBuf> {
    let macos = binary.parent()?;
    if macos.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents = macos.parent()?;
    if contents.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let bundle = contents.parent()?;
    if bundle.extension()?.to_str()? != "app" {
        return None;
    }
    Some(bundle.to_path_buf())
}

#[cfg(test)]
mod tests;
