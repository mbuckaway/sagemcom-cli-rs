// SPDX-License-Identifier: MIT

//! Validate one configuration value by value.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::paths::{Platform, default_socket_path};
use crate::schema::{
    Config, ConnectionConfig, ControlConfig, DaemonConfig, LoggingConfig, ModemConfig, ProbesConfig,
};

/// Set the directory permission bits that let another user write the socket path.
const GROUP_OR_OTHER_WRITE: u32 = 0o022;

/// Set the accepted range of the modem port.
const PORT_BOUNDS: Bounds = Bounds {
    min: 1,
    max: 65_535,
    rule: "1..=65535",
};
/// Set the accepted range of the minimum request interval.
const INTERVAL_BOUNDS: Bounds = Bounds {
    min: 0,
    max: 86_400_000,
    rule: "0..=86400000",
};
/// Set the accepted range of the daemon interval.
const DAEMON_INTERVAL_BOUNDS: Bounds = Bounds {
    min: 1,
    max: 86_400,
    rule: "1..=86400",
};
/// Set the accepted range of the two thirty-day timers.
const THIRTY_DAYS_BOUNDS: Bounds = Bounds {
    min: 0,
    max: 2_592_000,
    rule: "0..=2592000",
};
/// Set the accepted range of the log file count.
const MAX_FILES_BOUNDS: Bounds = Bounds {
    min: 1,
    max: 100,
    rule: "1..=100",
};
/// Set the time zone spelling that selects the system zone.
const SYSTEM_TIMEZONE: &str = "system";
/// Set the interface spelling that selects automatic detection.
const AUTO_INTERFACE: &str = "auto";
/// Set the largest number of probe sites.
const MAX_SITES: usize = 16;
/// Set the largest length of one probe site.
const MAX_SITE_LENGTH: usize = 2048;

/// Hold one inclusive range and its operator-facing spelling.
#[derive(Clone, Copy)]
struct Bounds {
    min: i128,
    max: i128,
    rule: &'static str,
}

/// Report a configuration value that breaks one rule.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    /// Report a required value that is empty.
    #[error("required key `{key}` is empty; run `sagemcom config set {key} <value>`")]
    Required {
        /// Set the dotted key.
        key: &'static str,
    },
    /// Report a number outside its accepted range.
    #[error("`{key}` must be {rule}; found {value}")]
    Range {
        /// Set the dotted key.
        key: &'static str,
        /// Set the accepted range.
        rule: &'static str,
        /// Set the rejected value.
        value: String,
    },
    /// Report a timeout that is not a positive finite number.
    #[error("`{key}` must be a finite number greater than zero; found {value}")]
    Timeout {
        /// Set the dotted key.
        key: &'static str,
        /// Set the rejected value.
        value: String,
    },
    /// Report a probe list with the wrong number of sites.
    #[error("`{key}` must hold 1 to 16 sites; found {count}")]
    SiteCount {
        /// Set the dotted key.
        key: &'static str,
        /// Set the rejected count.
        count: usize,
    },
    /// Report a probe site that is too long.
    #[error("`{key}` site {index} is longer than 2048 characters; found {length}")]
    SiteTooLong {
        /// Set the dotted key.
        key: &'static str,
        /// Set the zero-based site index.
        index: usize,
        /// Set the rejected length.
        length: usize,
    },
    /// Report a probe site that is not an absolute HTTP or HTTPS URL with a host.
    #[error("`{key}` site {index} is not an absolute http or https URL with a host: `{value}`")]
    SiteUrl {
        /// Set the dotted key.
        key: &'static str,
        /// Set the zero-based site index.
        index: usize,
        /// Set the rejected value.
        value: String,
    },
    /// Report a weekly schedule that sets only one of its two keys.
    #[error("`{key}` and `{other}` must be set together")]
    WeeklyPairIncomplete {
        /// Set the dotted key that is set.
        key: &'static str,
        /// Set the dotted key that is missing.
        other: &'static str,
    },
    /// Report a weekly schedule that conflicts with the repeat interval.
    #[error("`{key}` cannot be set while `daemon.scheduled_reboot_secs` is not zero")]
    WeeklyPairConflict {
        /// Set the dotted key.
        key: &'static str,
    },
    /// Report a time zone that the process does not know.
    #[error("`{key}` must be `system` or a time zone that jiff knows; found `{value}`")]
    Timezone {
        /// Set the dotted key.
        key: &'static str,
        /// Set the rejected value.
        value: String,
    },
    /// Report a network interface that does not exist.
    #[error("`{key}` must be `auto` or an existing network interface; found `{value}`")]
    Interface {
        /// Set the dotted key.
        key: &'static str,
        /// Set the rejected value.
        value: String,
    },
    /// Report a socket parent directory that another user can write.
    #[error(
        "the parent {path} of the control socket lets group or other users write it (mode {mode:o}); run `chmod go-w {path}`"
    )]
    SocketParentMode {
        /// Set the parent directory path.
        path: PathBuf,
        /// Set the rejected mode.
        mode: u32,
    },
    /// Report a socket parent directory whose mode cannot be read.
    #[error("cannot read the mode of {path}: {message}")]
    SocketParentRead {
        /// Set the parent directory path.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
}

/// Validate one complete configuration.
///
/// The check stops at the first rule that fails, so each error names one key
/// and one value that the operator can correct.
///
/// # Errors
///
/// Return [`ValidationError`] when a required value is empty, when a number is
/// outside its range, when the weekly schedule is inconsistent, when the time
/// zone or interface is unknown, when a probe site is invalid, or when the
/// control socket parent is not private.
pub fn validate(config: &Config) -> Result<(), ValidationError> {
    validate_modem(&config.modem)?;
    validate_connection(&config.connection)?;
    validate_daemon(&config.daemon)?;
    validate_probes(&config.probes)?;
    validate_control(&config.control)?;
    validate_logging(&config.logging)
}

fn validate_modem(config: &ModemConfig) -> Result<(), ValidationError> {
    ensure_required("modem.host", &config.host)?;
    ensure_required("modem.user", &config.user)?;
    ensure_required("modem.password", config.password.expose())?;
    ensure_range(i128::from(config.port), "modem.port", PORT_BOUNDS)
}

fn validate_connection(config: &ConnectionConfig) -> Result<(), ValidationError> {
    ensure_positive_finite("connection.timeout_secs", config.timeout_secs)?;
    ensure_range(
        i128::from(config.min_request_interval_ms),
        "connection.min_request_interval_ms",
        INTERVAL_BOUNDS,
    )
}

fn validate_daemon(config: &DaemonConfig) -> Result<(), ValidationError> {
    ensure_range(
        i128::from(config.interval_secs),
        "daemon.interval_secs",
        DAEMON_INTERVAL_BOUNDS,
    )?;
    ensure_positive("daemon.probe_timeout_secs", config.probe_timeout_secs)?;
    ensure_positive("daemon.failure_threshold", config.failure_threshold)?;
    ensure_non_negative("daemon.reboot_cooldown_secs", config.reboot_cooldown_secs)?;
    ensure_positive("daemon.max_reboots_per_run", config.max_reboots_per_run)?;
    ensure_range(
        i128::from(config.stuck_modem_cooldown_secs),
        "daemon.stuck_modem_cooldown_secs",
        THIRTY_DAYS_BOUNDS,
    )?;
    ensure_range(
        i128::from(config.scheduled_reboot_secs),
        "daemon.scheduled_reboot_secs",
        THIRTY_DAYS_BOUNDS,
    )?;
    validate_schedule(config)?;
    validate_timezone(&config.schedule_timezone)?;
    validate_interface(&config.interface)
}

fn validate_schedule(config: &DaemonConfig) -> Result<(), ValidationError> {
    let weekday_set = !config.scheduled_reboot_weekday.is_empty();
    let time_set = !config.scheduled_reboot_time.is_empty();
    match (weekday_set, time_set) {
        (true, false) => Err(ValidationError::WeeklyPairIncomplete {
            key: "daemon.scheduled_reboot_weekday",
            other: "daemon.scheduled_reboot_time",
        }),
        (false, true) => Err(ValidationError::WeeklyPairIncomplete {
            key: "daemon.scheduled_reboot_time",
            other: "daemon.scheduled_reboot_weekday",
        }),
        (true, true) if config.scheduled_reboot_secs != 0 => {
            Err(ValidationError::WeeklyPairConflict {
                key: "daemon.scheduled_reboot_weekday",
            })
        }
        (false, false) | (true, true) => Ok(()),
    }
}

fn validate_timezone(value: &str) -> Result<(), ValidationError> {
    if value == SYSTEM_TIMEZONE || jiff::tz::TimeZone::get(value).is_ok() {
        Ok(())
    } else {
        Err(ValidationError::Timezone {
            key: "daemon.schedule_timezone",
            value: value.to_owned(),
        })
    }
}

fn validate_interface(value: &str) -> Result<(), ValidationError> {
    if value == AUTO_INTERFACE || interface_exists(value) {
        Ok(())
    } else {
        Err(ValidationError::Interface {
            key: "daemon.interface",
            value: value.to_owned(),
        })
    }
}

fn interface_exists(name: &str) -> bool {
    if_addrs::get_if_addrs()
        .is_ok_and(|interfaces| interfaces.iter().any(|interface| interface.name == name))
}

fn validate_probes(config: &ProbesConfig) -> Result<(), ValidationError> {
    let count = config.sites.len();
    if !(1..=MAX_SITES).contains(&count) {
        return Err(ValidationError::SiteCount {
            key: "probes.sites",
            count,
        });
    }
    for (index, site) in config.sites.iter().enumerate() {
        let length = site.chars().count();
        if length > MAX_SITE_LENGTH {
            return Err(ValidationError::SiteTooLong {
                key: "probes.sites",
                index,
                length,
            });
        }
        if !is_http_url(site) {
            return Err(ValidationError::SiteUrl {
                key: "probes.sites",
                index,
                value: site.clone(),
            });
        }
    }
    Ok(())
}

fn is_http_url(value: &str) -> bool {
    url_host(value).is_some()
}

fn url_host(value: &str) -> Option<&str> {
    let (scheme, rest) = value.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_user, host)| host);
    let host = match host_port.strip_prefix('[') {
        Some(bracketed) => bracketed.split_once(']').map(|(host, _rest)| host)?,
        None => host_port
            .split_once(':')
            .map_or(host_port, |(host, _port)| host),
    };
    Some(host).filter(|host| !host.is_empty())
}

fn validate_control(config: &ControlConfig) -> Result<(), ValidationError> {
    let Some(path) = resolve_socket_path(config) else {
        return Ok(());
    };
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() {
        return Ok(());
    }
    match fs::metadata(parent) {
        Ok(metadata) => check_parent_mode(parent, &metadata),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(ValidationError::SocketParentRead {
            path: parent.to_path_buf(),
            message: error.to_string(),
        }),
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "the configuration crate is the single environment reader"
)]
fn resolve_socket_path(config: &ControlConfig) -> Option<PathBuf> {
    if !config.socket_path.is_empty() {
        return Some(PathBuf::from(&config.socket_path));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_RUNTIME_DIR").and_then(|value| value.into_string().ok());
    default_socket_path(Platform::current(), home.as_deref(), xdg.as_deref())
}

fn check_parent_mode(path: &Path, metadata: &fs::Metadata) -> Result<(), ValidationError> {
    let mode = metadata.permissions().mode() & 0o777;
    // The socket itself is created with the daemon's umask, so connect access is
    // already restricted. What the directory must not allow is squatting: another
    // user replacing or pre-creating the socket path.
    if mode & GROUP_OR_OTHER_WRITE == 0 {
        Ok(())
    } else {
        Err(ValidationError::SocketParentMode {
            path: path.to_path_buf(),
            mode,
        })
    }
}

fn validate_logging(config: &LoggingConfig) -> Result<(), ValidationError> {
    ensure_required("logging.filter", &config.filter)?;
    ensure_positive_unsigned("logging.max_bytes", config.max_bytes)?;
    ensure_range(
        i128::from(config.max_files),
        "logging.max_files",
        MAX_FILES_BOUNDS,
    )
}

fn ensure_required(key: &'static str, value: &str) -> Result<(), ValidationError> {
    if value.is_empty() {
        Err(ValidationError::Required { key })
    } else {
        Ok(())
    }
}

fn ensure_range(value: i128, key: &'static str, bounds: Bounds) -> Result<(), ValidationError> {
    if (bounds.min..=bounds.max).contains(&value) {
        Ok(())
    } else {
        Err(ValidationError::Range {
            key,
            rule: bounds.rule,
            value: value.to_string(),
        })
    }
}

fn ensure_positive(key: &'static str, value: i64) -> Result<(), ValidationError> {
    if value > 0 {
        Ok(())
    } else {
        Err(ValidationError::Range {
            key,
            rule: "> 0",
            value: value.to_string(),
        })
    }
}

fn ensure_non_negative(key: &'static str, value: i64) -> Result<(), ValidationError> {
    if value >= 0 {
        Ok(())
    } else {
        Err(ValidationError::Range {
            key,
            rule: ">= 0",
            value: value.to_string(),
        })
    }
}

fn ensure_positive_unsigned(key: &'static str, value: u64) -> Result<(), ValidationError> {
    if value > 0 {
        Ok(())
    } else {
        Err(ValidationError::Range {
            key,
            rule: "> 0",
            value: value.to_string(),
        })
    }
}

fn ensure_positive_finite(key: &'static str, value: f64) -> Result<(), ValidationError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(ValidationError::Timeout {
            key,
            value: value.to_string(),
        })
    }
}

#[cfg(test)]
mod tests;
