// SPDX-License-Identifier: MIT

//! Render and install the platform service file.
//!
//! The templates are runtime data, never `include_str!`-ed into the binary.
//! [`install`] resolves the platform template, renders it once against a
//! placeholder table, writes it 0644, and returns the exact enable command.
//! It never runs a service manager. [`uninstall`] runs the platform stop
//! through an injected closure, ignores its status, and removes the file.
//!
//! Both functions take the platform, the install paths and the environment
//! lookup as seams, so every branch is testable without a real service
//! manager (`CI-AND-RELEASE.md` §7.1).

use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::cli::ExitStatus;
use crate::config::{self, Platform};

/// Set the `LaunchAgent` label and the systemd instance name.
const LABEL: &str = "com.mbuckaway.sagemcom-daemon";
/// Set the `LaunchAgent` template file name.
const PLIST_TEMPLATE: &str = "com.mbuckaway.sagemcom-daemon.plist.in";
/// Set the installed `LaunchAgent` file name.
const PLIST_FILE: &str = "com.mbuckaway.sagemcom-daemon.plist";
/// Set the systemd template file name.
const UNIT_TEMPLATE: &str = "sagemcom-daemon.service.in";
/// Set the installed systemd unit file name.
const UNIT_FILE: &str = "sagemcom-daemon.service";
/// Set the data directories that Linux searches when `$XDG_DATA_DIRS` is unset.
const DEFAULT_XDG_DATA_DIRS: &str = "/usr/local/share:/usr/share";
/// Set the systemd enable command that `install` prints.
const LINUX_ENABLE: &str =
    "systemctl --user daemon-reload && systemctl --user enable --now sagemcom-daemon";
/// Set the config suffix that the home default uses.
const HOME_CONFIG_SUFFIX: &str = ".config/sagemcom/daemon.toml";
/// Set the home config form that the systemd unit uses.
const LINUX_CONFIG_PATH: &str = "%h/.config/sagemcom/daemon.toml";
/// Set the mode of the written service file.
const FILE_MODE: u32 = 0o644;

/// Hold the binary and config paths that one service file renders.
#[derive(Debug, Clone, Copy)]
pub struct InstallPaths<'a> {
    /// Set the daemon binary path.
    pub binary: &'a Path,
    /// Set the resolved config path, or `None` for the platform default.
    pub config: Option<&'a Path>,
}

/// Report one completed install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    /// Set the path that received the rendered service file.
    pub target: PathBuf,
    /// Set the exact enable command for the operator to run.
    pub enable: String,
}

/// Report one completed uninstall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallReport {
    /// Set the path that the command targeted.
    pub target: PathBuf,
    /// Report whether this run removed the file.
    pub removed: bool,
}

/// Report a failed service action.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServiceError {
    /// Report that no data directory holds the platform template.
    #[error(
        "cannot find the service template {name}; set SAGEMCOM_DATA_DIR or install the package"
    )]
    MissingTemplate {
        /// Set the expected template file name.
        name: &'static str,
    },
    /// Report a template that exists but cannot be read.
    #[error("cannot read the service template {path}: {message}")]
    ReadTemplate {
        /// Set the template path.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
    /// Report a template token that the placeholder table does not hold.
    #[error("unknown placeholder {token} in the service template")]
    UnknownPlaceholder {
        /// Set the token between the braces.
        token: String,
    },
    /// Report that `HOME` is absent or empty.
    #[error("cannot resolve the home directory: set HOME")]
    Home,
    /// Report a home directory whose metadata cannot be read.
    #[error("cannot read the home directory: {message}")]
    HomeRead {
        /// Set the operating-system message.
        message: String,
    },
    /// Report a service file or parent directory that cannot be written.
    #[error("cannot write {path}: {message}")]
    Write {
        /// Set the path that failed.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
    /// Report a service file that cannot be removed.
    #[error("cannot remove {path}: {message}")]
    Remove {
        /// Set the path that failed.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
}

impl ServiceError {
    /// Return the process exit status that this error reports.
    ///
    /// Every service error is invalid usage, so the caller exits 2.
    #[must_use]
    pub fn status(&self) -> ExitStatus {
        ExitStatus::Usage
    }
}

/// Hold the values that one service template substitutes.
struct Placeholders {
    /// Set the absolute daemon binary path.
    binary: String,
    /// Set the config path that the service passes to the daemon.
    config: String,
    /// Set the `LaunchAgent` label.
    label: &'static str,
    /// Set the macOS standard-output log path.
    stdout_log: String,
    /// Set the macOS standard-error log path.
    stderr_log: String,
}

impl Placeholders {
    /// Return the value of one token, or `None` when the token is unknown.
    fn lookup(&self, token: &str) -> Option<&str> {
        match token {
            "BINARY" => Some(&self.binary),
            "CONFIG" => Some(&self.config),
            "LABEL" => Some(self.label),
            "STDOUT_LOG" => Some(&self.stdout_log),
            "STDERR_LOG" => Some(&self.stderr_log),
            _ => None,
        }
    }
}

/// Render the platform template and write it to the user target.
///
/// The function resolves the config path from [`InstallPaths::config`] or the
/// platform default. On Linux it renders the systemd `%h` form only when the
/// config path is the home default; any other config path is rendered
/// absolute. On macOS the config path is always absolute. The function never
/// runs a service manager. It returns the enable command so the caller can
/// print it and the operator stays in control.
///
/// # Errors
///
/// Return [`ServiceError::Home`] when `HOME` is absent, [`ServiceError::MissingTemplate`]
/// when no data directory holds the template, [`ServiceError::ReadTemplate`] when
/// the template cannot be read, [`ServiceError::UnknownPlaceholder`] when the
/// template holds an unknown token, and [`ServiceError::Write`] when the target
/// or its parent cannot be written.
pub fn install(
    platform: Platform,
    paths: InstallPaths<'_>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<InstallReport, ServiceError> {
    let body = render_platform(platform, paths, env)?;
    let target = target_path(platform, env)?;
    create_parent(&target)?;
    write_service_file(&target, &body)?;
    let enable = enable_command(platform, env, &target)?;
    Ok(InstallReport { target, enable })
}

/// Run the platform stop, then remove the user service file.
///
/// The stop command is best effort: its error and its non-zero status are
/// ignored, so a missing service manager does not block the removal. A file
/// that is already absent is success. The config and the logs stay.
///
/// # Errors
///
/// Return [`ServiceError::Home`] when `HOME` is absent, [`ServiceError::HomeRead`]
/// when the home metadata cannot be read, and [`ServiceError::Remove`] when the
/// file exists but cannot be removed.
pub fn uninstall(
    platform: Platform,
    env: &dyn Fn(&str) -> Option<String>,
    run: &dyn Fn(&[&str]) -> std::io::Result<()>,
) -> Result<UninstallReport, ServiceError> {
    let target = target_path(platform, env)?;
    if !target.exists() {
        return Ok(UninstallReport {
            target,
            removed: false,
        });
    }
    stop_service(platform, env, run)?;
    match fs::remove_file(&target) {
        Ok(()) => Ok(UninstallReport {
            target,
            removed: true,
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(UninstallReport {
            target,
            removed: false,
        }),
        Err(error) => Err(ServiceError::Remove {
            path: target,
            message: error.to_string(),
        }),
    }
}

/// Return the template file name that the platform uses.
#[must_use]
fn template_name(platform: Platform) -> &'static str {
    match platform {
        Platform::MacOs => PLIST_TEMPLATE,
        Platform::Linux => UNIT_TEMPLATE,
    }
}

/// Return the data directory that holds the platform template.
///
/// `$SAGEMCOM_DATA_DIR` is the explicit override and is authoritative. Without
/// it, the search tries `<dir(exe)>/../share/sagemcom/packaging`, then each
/// `$XDG_DATA_DIRS` entry plus `/sagemcom/packaging`.
fn template_dir(
    platform: Platform,
    exe: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf, ServiceError> {
    let name = template_name(platform);
    if let Some(dir) = env("SAGEMCOM_DATA_DIR").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    if let Ok(canonical) = exe.canonicalize()
        && let Some(prefix) = canonical.parent().and_then(Path::parent)
    {
        let candidate = prefix.join("share/sagemcom/packaging");
        if candidate.join(name).is_file() {
            return Ok(candidate);
        }
    }
    let data_dirs = env("XDG_DATA_DIRS")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_XDG_DATA_DIRS.to_owned());
    for entry in data_dirs.split(':').filter(|entry| !entry.is_empty()) {
        let candidate = Path::new(entry).join("sagemcom/packaging");
        if candidate.join(name).is_file() {
            return Ok(candidate);
        }
    }
    Err(ServiceError::MissingTemplate { name })
}

/// Read the platform template from its resolved data directory.
fn load_template(
    platform: Platform,
    exe: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, ServiceError> {
    let name = template_name(platform);
    let path = template_dir(platform, exe, env)?.join(name);
    fs::read_to_string(&path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => ServiceError::MissingTemplate { name },
        _ => ServiceError::ReadTemplate {
            path,
            message: error.to_string(),
        },
    })
}

/// Build the placeholder table for one platform and home directory.
fn placeholders(
    platform: Platform,
    paths: InstallPaths<'_>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Placeholders, ServiceError> {
    let home = config::home_path(env).ok_or(ServiceError::Home)?;
    let config_path = config::resolve_config_path(paths.config, env).ok_or(ServiceError::Home)?;
    let canonical = match paths.binary.canonicalize() {
        Ok(path) => path,
        Err(_) => paths.binary.to_path_buf(),
    };
    let binary = display(&canonical);
    let config = match platform {
        Platform::Linux if config_path == home.join(HOME_CONFIG_SUFFIX) => {
            LINUX_CONFIG_PATH.to_owned()
        }
        Platform::MacOs | Platform::Linux => display(&config_path),
    };
    let (stdout_log, stderr_log) = match platform {
        Platform::MacOs => (
            display(&home.join("Library/Logs/sagemcom-daemon.log")),
            display(&home.join("Library/Logs/sagemcom-daemon.err.log")),
        ),
        Platform::Linux => (String::new(), String::new()),
    };
    Ok(Placeholders {
        binary,
        config,
        label: LABEL,
        stdout_log,
        stderr_log,
    })
}

/// Return one path as display text.
fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Load the platform template and render it.
fn render_platform(
    platform: Platform,
    paths: InstallPaths<'_>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, ServiceError> {
    let values = placeholders(platform, paths, env)?;
    let template = load_template(platform, paths.binary, env)?;
    render(&template, &values)
}

/// Replace every `{{TOKEN}}` in one template with one pass.
///
/// A substituted value is copied verbatim and is never scanned again, so a
/// value that holds `{{` cannot expand a second token.
fn render(template: &str, values: &Placeholders) -> Result<String, ServiceError> {
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, tail)) = rest.split_once("{{") {
        rendered.push_str(before);
        let Some((token, after)) = tail.split_once("}}") else {
            rendered.push_str("{{");
            rendered.push_str(tail);
            return Ok(rendered);
        };
        if let Some(value) = values.lookup(token) {
            rendered.push_str(value);
        } else {
            return Err(ServiceError::UnknownPlaceholder {
                token: token.to_owned(),
            });
        }
        rest = after;
    }
    rendered.push_str(rest);
    Ok(rendered)
}

/// Return the service file that `install` writes.
fn target_path(
    platform: Platform,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf, ServiceError> {
    let home = config::home_path(env).ok_or(ServiceError::Home)?;
    Ok(install_target(platform, &home, env))
}

/// Return the service file path for one resolved home directory.
fn install_target(
    platform: Platform,
    home: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> PathBuf {
    match platform {
        Platform::MacOs => home.join("Library/LaunchAgents").join(PLIST_FILE),
        Platform::Linux => env("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map_or_else(
                || home.join(".config/systemd/user").join(UNIT_FILE),
                |directory| Path::new(&directory).join("systemd/user").join(UNIT_FILE),
            ),
    }
}

/// Create the parent directory of one service file when it is absent.
fn create_parent(path: &Path) -> Result<(), ServiceError> {
    let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    else {
        return Ok(());
    };
    fs::DirBuilder::new()
        .recursive(true)
        .create(parent)
        .map_err(|error| write_error(parent, &error))
}

/// Write one service file with mode 0644.
fn write_service_file(path: &Path, body: &str) -> Result<(), ServiceError> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(FILE_MODE)
        .open(path)
        .map_err(|error| write_error(path, &error))?;
    file.write_all(body.as_bytes())
        .map_err(|error| write_error(path, &error))?;
    drop(file);
    fs::set_permissions(path, fs::Permissions::from_mode(FILE_MODE))
        .map_err(|error| write_error(path, &error))
}

/// Build one write error for a path.
fn write_error(path: &Path, error: &std::io::Error) -> ServiceError {
    ServiceError::Write {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}

/// Return the enable command for the platform.
fn enable_command(
    platform: Platform,
    env: &dyn Fn(&str) -> Option<String>,
    target: &Path,
) -> Result<String, ServiceError> {
    match platform {
        Platform::MacOs => {
            let home = config::home_path(env).ok_or(ServiceError::Home)?;
            let uid = home_uid(&home)?;
            Ok(format!(
                "launchctl bootstrap gui/{uid} {}",
                target.display()
            ))
        }
        Platform::Linux => Ok(LINUX_ENABLE.to_owned()),
    }
}

/// Return the uid that owns the home directory.
fn home_uid(home: &Path) -> Result<u32, ServiceError> {
    fs::metadata(home)
        .map(|metadata| metadata.uid())
        .map_err(|error| ServiceError::HomeRead {
            message: error.to_string(),
        })
}

/// Run the platform stop command and ignore its status.
fn stop_service(
    platform: Platform,
    env: &dyn Fn(&str) -> Option<String>,
    run: &dyn Fn(&[&str]) -> std::io::Result<()>,
) -> Result<(), ServiceError> {
    match platform {
        Platform::MacOs => {
            let home = config::home_path(env).ok_or(ServiceError::Home)?;
            let uid = home_uid(&home)?;
            let service = format!("gui/{uid}/{LABEL}");
            drop(run(&["launchctl", "bootout", &service]));
            Ok(())
        }
        Platform::Linux => {
            drop(run(&[
                "systemctl",
                "--user",
                "disable",
                "--now",
                "sagemcom-daemon",
            ]));
            drop(run(&["systemctl", "--user", "daemon-reload"]));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
