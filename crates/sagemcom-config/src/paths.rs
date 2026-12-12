// SPDX-License-Identifier: MIT

//! Own the default paths that each operating system uses.

use std::path::{Path, PathBuf};

/// Set the longest socket path that a Unix-domain address can hold on Linux.
#[cfg(target_os = "linux")]
pub const MAX_SOCKET_PATH: usize = 107;

/// Set the longest socket path that a Unix-domain address can hold on macOS.
#[cfg(not(target_os = "linux"))]
pub const MAX_SOCKET_PATH: usize = 103;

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

#[cfg(test)]
mod tests;
