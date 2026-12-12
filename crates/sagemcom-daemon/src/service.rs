// SPDX-License-Identifier: MIT

//! Render, install, start and remove the platform service file.
//!
//! The templates are runtime data, never `include_str!`-ed into the binary.
//! [`install`] resolves the platform template, renders it once against a
//! placeholder table, writes it 0644 through a same-directory temporary file
//! and a rename, and returns the exact enable command. It never runs a service
//! manager. [`start`] starts the installed service through an injected closure,
//! and [`uninstall`] stops it the same way, removes the file, and then reloads
//! Linux.
//!
//! Every function takes the platform, the install paths and the environment
//! lookup as seams, so every branch is testable without a real service manager
//! (`CI-AND-RELEASE.md` §7.1).

use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sagemcom_config::paths::Platform;

use crate::cli::ExitStatus;
use crate::config;

/// Set the `LaunchAgent` label and the systemd instance name.
const LABEL: &str = "ca.buckaway.sagemcom-daemon";
/// Set the `LaunchAgent` template file name.
const PLIST_TEMPLATE: &str = "ca.buckaway.sagemcom-daemon.plist.in";
/// Set the installed `LaunchAgent` file name.
const PLIST_FILE: &str = "ca.buckaway.sagemcom-daemon.plist";
/// Set the systemd template file name.
const UNIT_TEMPLATE: &str = "sagemcom-daemon.service.in";
/// Set the installed systemd unit file name.
const UNIT_FILE: &str = "sagemcom-daemon.service";
/// Set the environment variable that overrides the daemon binary path.
const BINARY_ENV: &str = "SAGEMCOM_DAEMON_BINARY";
/// Set the app-bundle executable path relative to the binary directory.
const BUNDLE_BINARY: &str =
    "../libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon";
/// Set the systemd instance name that `start` passes to `systemctl`.
const SYSTEMD_SERVICE: &str = "sagemcom-daemon";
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
    /// Set the daemon binary path that the service file runs.
    pub binary: &'a Path,
    /// Set the running executable path that locates the install prefix.
    ///
    /// A macOS package puts the app bundle under `libexec`, so the prefix is
    /// the parent of the binary that the operator invoked, never the parent
    /// of [`InstallPaths::binary`].
    pub running: &'a Path,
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

/// Report one completed start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartReport {
    /// Set the service name that the command started.
    pub service: String,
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
    /// Report a template token that is never closed.
    #[error("unclosed placeholder in the service template")]
    UnclosedPlaceholder,
    /// Report a substituted value that holds a control character.
    #[error("the service template value {token} holds a control character")]
    ControlCharacter {
        /// Set the token whose value holds the character.
        token: String,
    },
    /// Report a working directory that cannot be resolved.
    #[error("cannot resolve the current directory: {message}")]
    CurrentDir {
        /// Set the operating-system message.
        message: String,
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
    /// Report that the platform service file is absent.
    #[error("the service file {path} is missing; run `sagemcom-daemon install` first")]
    NotInstalled {
        /// Set the expected service file path.
        path: PathBuf,
    },
    /// Report a service manager command that failed.
    #[error("cannot start the service: {message}")]
    Start {
        /// Set the command failure and its hint.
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
            "STDERR_LOG" => Some(&self.stderr_log),
            _ => None,
        }
    }
}

/// Render the platform template and write it to the user target.
///
/// The function resolves the config path from [`InstallPaths::config`] or the
/// platform default. A relative config path is resolved against the working
/// directory. On Linux it renders the systemd `%h` form only when the config
/// path is the home default; any other config path is rendered absolute. On
/// macOS the config path is always absolute. It finds the template from the
/// prefix of [`InstallPaths::running`], renders [`InstallPaths::binary`] as the
/// program to run, escapes each substituted value for the file syntax, writes
/// through a temporary file and a rename, and never runs a service manager. It
/// returns the enable command so the caller can print it and the operator stays
/// in control.
///
/// # Errors
///
/// Return [`ServiceError::Home`] when `HOME` is absent, [`ServiceError::CurrentDir`]
/// when a relative config path cannot be resolved, [`ServiceError::MissingTemplate`]
/// when no data directory holds the template, [`ServiceError::ReadTemplate`] when
/// the template cannot be read, [`ServiceError::UnknownPlaceholder`] when the
/// template holds an unknown token, [`ServiceError::UnclosedPlaceholder`] when a
/// token is never closed, [`ServiceError::ControlCharacter`] when a substituted
/// value holds a newline, carriage return or NUL, and [`ServiceError::Write`]
/// when the target or its parent cannot be written.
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

/// Return the daemon binary that the service file should run.
///
/// `$SAGEMCOM_DAEMON_BINARY` wins when it is set and non-empty. Otherwise the
/// app bundle beside the running binary wins when its executable exists, so
/// macOS records a Local Network grant against a bundle identity. A source
/// build without the bundle runs the running binary itself. The returned path
/// is not canonicalized; [`install`] canonicalizes a binary that exists.
#[must_use]
pub(crate) fn resolve_daemon_binary(exe: &Path, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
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

/// Return the app bundle that holds the resolved daemon binary.
///
/// The function resolves the binary with [`resolve_daemon_binary`] and then
/// reads the bundle from a binary at `<bundle>.app/Contents/MacOS/<name>`. A
/// source build returns `None`.
#[must_use]
pub(crate) fn resolve_bundle(exe: &Path, env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let bundle = bundle_root(&resolve_daemon_binary(exe, env))?;
    Some(bundle.canonicalize().unwrap_or(bundle))
}

/// Return the `.app` ancestor of a binary under `Contents/MacOS`.
fn bundle_root(binary: &Path) -> Option<PathBuf> {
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

/// Stop the platform service, remove the user service file, then reload.
///
/// The stop always runs, even when the file is absent, so a service that a
/// stale manager still holds is stopped. The stop command is best effort: its
/// error and its non-zero status are ignored, so a missing service manager
/// does not block the removal. A file that is already absent is success. The
/// config and the logs stay. On Linux the reload runs after the removal so the
/// removed unit is not loaded again.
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
    stop_service(platform, env, run)?;
    let removed = match fs::remove_file(&target) {
        Ok(()) => true,
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => {
            return Err(ServiceError::Remove {
                path: target,
                message: error.to_string(),
            });
        }
    };
    reload_service(platform, run);
    Ok(UninstallReport { target, removed })
}

/// Start the installed platform service.
///
/// Every `launchctl` or `systemctl` call goes through `run`, the same seam that
/// [`uninstall`] uses, so the command never starts a service manager itself. On
/// macOS the function asks `launchctl print` whether the label is loaded and
/// chooses `bootstrap` for a stopped label or `kickstart -k` for a running one.
/// On Linux it reloads the user manager and starts the unit. A missing service
/// file is an error that tells the operator to run `sagemcom-daemon install`.
///
/// # Errors
///
/// Return [`ServiceError::Home`] when `HOME` is absent,
/// [`ServiceError::HomeRead`] when the home metadata cannot be read,
/// [`ServiceError::NotInstalled`] when the installed service file is absent,
/// and [`ServiceError::Start`] when a service manager command fails.
pub fn start(
    platform: Platform,
    env: &dyn Fn(&str) -> Option<String>,
    run: &dyn Fn(&[&str]) -> std::io::Result<()>,
) -> Result<StartReport, ServiceError> {
    match platform {
        Platform::MacOs => start_macos(env, run)?,
        Platform::Linux => start_linux(env, run)?,
    }
    Ok(StartReport {
        service: service_name(platform).to_owned(),
    })
}

/// Return the service name that `start` reports.
fn service_name(platform: Platform) -> &'static str {
    match platform {
        Platform::MacOs => LABEL,
        Platform::Linux => SYSTEMD_SERVICE,
    }
}

/// Start the installed `LaunchAgent`.
fn start_macos(
    env: &dyn Fn(&str) -> Option<String>,
    run: &dyn Fn(&[&str]) -> std::io::Result<()>,
) -> Result<(), ServiceError> {
    let home = config::home_path(env).ok_or(ServiceError::Home)?;
    let uid = home_uid(&home)?;
    let target = install_target(Platform::MacOs, &home, env);
    require_installed(&target)?;
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/{LABEL}");
    let result = if run(&["launchctl", "print", &service]).is_ok() {
        run(&["launchctl", "kickstart", "-k", &service])
    } else {
        // `launchctl bootstrap` takes a domain and the plist path. A service
        // target makes macOS exit 64 with "<service-target> takes a form of
        // <domain-target>/<service-id>" (macOS `launchctl` usage).
        let target_text = display(&target);
        run(&["launchctl", "bootstrap", &domain, target_text.as_str()])
    };
    result.map_err(|error| start_error(Platform::MacOs, env, &error))
}

/// Start the installed systemd user unit.
fn start_linux(
    env: &dyn Fn(&str) -> Option<String>,
    run: &dyn Fn(&[&str]) -> std::io::Result<()>,
) -> Result<(), ServiceError> {
    let target = target_path(Platform::Linux, env)?;
    require_installed(&target)?;
    let failure = |error: std::io::Error| start_error(Platform::Linux, env, &error);
    run(&["systemctl", "--user", "daemon-reload"]).map_err(failure)?;
    run(&["systemctl", "--user", "start", SYSTEMD_SERVICE]).map_err(failure)?;
    Ok(())
}

/// Reject a service file that `install` has not written.
fn require_installed(path: &Path) -> Result<(), ServiceError> {
    if path.is_file() {
        return Ok(());
    }
    Err(ServiceError::NotInstalled {
        path: path.to_path_buf(),
    })
}

/// Build the error of a failed service manager command.
///
/// Linux adds the lingering hint: without `loginctl enable-linger`, the user
/// manager is not running and `systemctl --user` fails.
fn start_error(
    platform: Platform,
    env: &dyn Fn(&str) -> Option<String>,
    error: &std::io::Error,
) -> ServiceError {
    let message = match platform {
        Platform::MacOs => error.to_string(),
        Platform::Linux => format!(
            "{error}; run `loginctl enable-linger {}` so the user manager starts at login",
            linux_user(env)
        ),
    };
    ServiceError::Start { message }
}

/// Return the user name that the Linux hint names.
fn linux_user(env: &dyn Fn(&str) -> Option<String>) -> String {
    env("USER")
        .filter(|value| !value.is_empty())
        .or_else(|| env("LOGNAME").filter(|value| !value.is_empty()))
        .unwrap_or_else(|| "<user>".to_owned())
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
/// it, the search tries `<dir(running)>/../share/sagemcom/packaging`, then each
/// `$XDG_DATA_DIRS` entry plus `/sagemcom/packaging`. Only Linux falls back to
/// `/usr/local/share:/usr/share` when `$XDG_DATA_DIRS` is unset.
fn template_dir(
    platform: Platform,
    running: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf, ServiceError> {
    let name = template_name(platform);
    if let Some(dir) = env("SAGEMCOM_DATA_DIR").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    if let Ok(canonical) = running.canonicalize()
        && let Some(prefix) = canonical.parent().and_then(Path::parent)
    {
        let candidate = prefix.join("share/sagemcom/packaging");
        if template_file(&candidate, name)? {
            return Ok(candidate);
        }
    }
    if let Some(data_dirs) = xdg_data_dirs(platform, env) {
        for entry in data_dirs.split(':').filter(|entry| !entry.is_empty()) {
            let candidate = Path::new(entry).join("sagemcom/packaging");
            if template_file(&candidate, name)? {
                return Ok(candidate);
            }
        }
    }
    Err(ServiceError::MissingTemplate { name })
}

/// Return the `$XDG_DATA_DIRS` value that this platform searches.
///
/// An explicit value wins on both platforms. Only Linux falls back to the
/// system data directories; macOS packages use the exe-relative path.
fn xdg_data_dirs(platform: Platform, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    env("XDG_DATA_DIRS")
        .filter(|value| !value.is_empty())
        .or_else(|| (platform == Platform::Linux).then(|| DEFAULT_XDG_DATA_DIRS.to_owned()))
}

/// Return whether one candidate directory holds the template.
///
/// A missing file moves the search to the next candidate. Any other metadata
/// failure, such as a permission error, is reported: treating it as missing
/// would hide an unreadable package.
fn template_file(candidate: &Path, name: &str) -> Result<bool, ServiceError> {
    let path = candidate.join(name);
    match fs::metadata(&path) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(ServiceError::ReadTemplate {
            path,
            message: error.to_string(),
        }),
    }
}

/// Read the platform template from its resolved data directory.
fn load_template(
    platform: Platform,
    running: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, ServiceError> {
    let name = template_name(platform);
    let path = template_dir(platform, running, env)?.join(name);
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
    let config_path = absolute_config(config_path)?;
    let canonical = match paths.binary.canonicalize() {
        Ok(path) => path,
        Err(_) => paths.binary.to_path_buf(),
    };
    let binary = escape_value(platform, &display(&canonical));
    let config = if platform == Platform::Linux && config_path == home.join(HOME_CONFIG_SUFFIX) {
        LINUX_CONFIG_PATH.to_owned()
    } else {
        escape_value(platform, &display(&config_path))
    };
    let stderr_log = match platform {
        Platform::MacOs => escape_value(
            platform,
            &display(&home.join("Library/Logs/sagemcom-daemon.err.log")),
        ),
        Platform::Linux => String::new(),
    };
    Ok(Placeholders {
        binary,
        config,
        label: LABEL,
        stderr_log,
    })
}

/// Resolve a relative config path against the working directory.
///
/// launchd, systemd and the app bundle resolve a relative `--config` against
/// `/`, so the rendered service file and the forwarded argument must carry an
/// absolute path.
pub(crate) fn absolute_config(path: PathBuf) -> Result<PathBuf, ServiceError> {
    if path.is_absolute() {
        return Ok(path);
    }
    std::env::current_dir()
        .map(|directory| directory.join(path))
        .map_err(|error| ServiceError::CurrentDir {
            message: error.to_string(),
        })
}

/// Escape one substituted value for the platform's file syntax.
fn escape_value(platform: Platform, value: &str) -> String {
    match platform {
        Platform::MacOs => xml_escape(value),
        Platform::Linux => value.replace('%', "%%"),
    }
}

/// Escape the three XML characters that a plist value may hold.
fn xml_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            other => escaped.push(other),
        }
    }
    escaped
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
    let template = load_template(platform, paths.running, env)?;
    render(&template, &values)
}

/// Replace every `{{TOKEN}}` in one template with one pass.
///
/// A substituted value is copied verbatim and is never scanned again, so a
/// value that holds `{{` cannot expand a second token. A value that holds a
/// newline, a carriage return or NUL is rejected: the service file is
/// line-oriented, so such a value could inject a directive. An unclosed `{{`
/// is an error rather than literal text.
fn render(template: &str, values: &Placeholders) -> Result<String, ServiceError> {
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, tail)) = rest.split_once("{{") {
        rendered.push_str(before);
        let Some((token, after)) = tail.split_once("}}") else {
            return Err(ServiceError::UnclosedPlaceholder);
        };
        let Some(value) = values.lookup(token) else {
            return Err(ServiceError::UnknownPlaceholder {
                token: token.to_owned(),
            });
        };
        if value
            .chars()
            .any(|character| matches!(character, '\n' | '\r' | '\0'))
        {
            return Err(ServiceError::ControlCharacter {
                token: token.to_owned(),
            });
        }
        rendered.push_str(value);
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

/// Write one service file atomically with mode 0644.
///
/// The body lands in a fresh file in the same directory and is then renamed
/// over the target. A failed write cannot truncate the previous file, and a
/// planted symlink is replaced rather than followed.
fn write_service_file(path: &Path, body: &str) -> Result<(), ServiceError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path.file_name().map_or_else(
        || "service".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let temp = write_temp(parent, &name, body)?;
    if let Err(error) = fs::rename(&temp, path) {
        remove_best_effort(&temp);
        return Err(write_error(path, &error));
    }
    Ok(())
}

/// Write one temporary service file in `parent`, retrying a name collision.
fn write_temp(parent: &Path, name: &str, body: &str) -> Result<PathBuf, ServiceError> {
    for _attempt in 0..8 {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{name}.{}.{sequence}.tmp", std::process::id()));
        match write_one(&candidate, body) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => {
                remove_best_effort(&candidate);
                return Err(write_error(&candidate, &error));
            }
        }
    }
    Err(write_error(
        parent,
        &std::io::Error::new(ErrorKind::AlreadyExists, "too many temporary service files"),
    ))
}

/// Write one file with mode 0644 and flush it to disk.
fn write_one(path: &Path, body: &str) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .open(path)?;
    file.write_all(body.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::set_permissions(path, fs::Permissions::from_mode(FILE_MODE))
}

/// Remove one temporary path and ignore a failure, because the caller reports
/// another error.
fn remove_best_effort(path: &Path) {
    if let Err(error) = fs::remove_file(path) {
        tracing::debug!(%error, "cannot remove a temporary service file");
    }
}

/// Count the temporary service files this process created.
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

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
            Ok(())
        }
    }
}

/// Reload the user manager after the unit file changed, ignoring its status.
///
/// The reload runs after the file is removed, so the manager observes the
/// removal. macOS has no equivalent step.
fn reload_service(platform: Platform, run: &dyn Fn(&[&str]) -> std::io::Result<()>) {
    if platform == Platform::Linux {
        drop(run(&["systemctl", "--user", "daemon-reload"]));
    }
}

#[cfg(test)]
mod tests;
