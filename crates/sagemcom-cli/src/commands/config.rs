// SPDX-License-Identifier: MIT

//! Implement the `sagemcom config` group: create, inspect and change the one
//! configuration file.
//!
//! The group runs before [`crate::config::resolve`], because `init`, `path`,
//! `migrate` and `doctor` must work when no configuration file exists. `set` is
//! the only durable mutation: it loads the file, applies the dotted key, lets
//! the configuration crate validate the whole document, saves it atomically and
//! then asks a running daemon to reload it. A daemon that does not answer never
//! fails a save.

use std::io::ErrorKind;
use std::io::Read as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use sagemcom_config::{
    Config, GetOptions, KeyError, Migration, keys, load, migrate, save, template, validate,
};
use serde_json::{Map, Value};

use crate::cli::{
    CliError, ConfigCommand, GlobalArgs, RunOutput, connection_timeout, finish, format_from_config,
};
use crate::config;
use crate::daemon_client::{self, DaemonClient, DaemonError};
use crate::exit::{EXIT_CONFIG, EXIT_NETWORK};
use crate::output::OutputOptions;

/// Set the dotted key that names the login password.
const PASSWORD_KEY: &str = "modem.password";
/// Set the exact mode of the configuration file.
const FILE_MODE: u32 = 0o600;
/// Set the permission bits that a private directory must not grant.
const GROUP_AND_OTHER: u32 = 0o077;
/// Set the permission bits that another user must not hold on a socket parent.
const GROUP_OR_OTHER_WRITE: u32 = 0o022;
/// Cap the near matches that an unknown key lists.
const MAX_NEAR_MATCHES: usize = 5;
/// Set the daemon reload path.
const DAEMON_RELOAD_PATH: &str = "/v1/reload";
/// Name the macOS grant marker that `sagemcom-daemon authorize` writes.
#[cfg(target_os = "macos")]
const GRANT_MARKER: &str = "local-network-grant";
/// Name the installed macOS launch agent.
#[cfg(target_os = "macos")]
const PLIST_FILE: &str = "ca.buckaway.sagemcom-daemon.plist";
/// Name the installed Linux systemd unit.
#[cfg(not(target_os = "macos"))]
const UNIT_FILE: &str = "sagemcom-daemon.service";
/// List the keys that a run needs before it can reach the modem.
const REQUIRED_KEYS: [&str; 3] = ["modem.host", "modem.user", PASSWORD_KEY];

/// Hold the inputs that `config init` needs besides the global flags.
struct InitInputs<'a> {
    /// Look up one environment value.
    env: &'a dyn Fn(&str) -> Option<String>,
    /// Set the effective user identifier, when it can be read.
    uid: Option<u32>,
}

/// Hold the options of one `config set` request.
struct SetRequest<'a> {
    /// Set the dotted `section.field` key.
    key: &'a str,
    /// Set the value from the argument, or read standard input when it is `None`.
    value: Option<String>,
    /// Read the value from standard input.
    stdin: bool,
}

/// Hold one resolved `config set` request.
struct SetValue<'a> {
    /// Set the dotted `section.field` key.
    key: &'a str,
    /// Set the value to store.
    value: String,
}

/// Hold the options of one `config migrate` request.
struct MigrateRequest<'a> {
    /// Set the directory that holds the old files.
    from: Option<&'a Path>,
    /// Overwrite an existing configuration file.
    force: bool,
    /// Set the environment file that supplies the password.
    import_env_file: Option<&'a Path>,
}

/// Run one configuration command.
///
/// # Errors
///
/// Return the path, read, parse, validation, write or daemon error of the
/// selected leaf.
pub(crate) async fn run(
    global: &GlobalArgs,
    command: ConfigCommand,
) -> Result<RunOutput, CliError> {
    let env: &dyn Fn(&str) -> Option<String> = &config::env_var;
    match command {
        ConfigCommand::Init { force } => run_init(
            global,
            force,
            &InitInputs {
                env,
                uid: current_uid(),
            },
        ),
        ConfigCommand::Path => run_path(global, env),
        ConfigCommand::List => run_list(global, env),
        ConfigCommand::Get { key } => run_get(global, &key, env),
        ConfigCommand::Set { key, value, stdin } => {
            let request = SetRequest {
                key: &key,
                value,
                stdin,
            };
            run_set(global, request, env).await
        }
        ConfigCommand::Migrate {
            from,
            force,
            import_env_file,
        } => {
            let request = MigrateRequest {
                from: from.as_deref(),
                force,
                import_env_file: import_env_file.as_deref(),
            };
            run_migrate(global, &request, env)
        }
        ConfigCommand::Doctor => run_doctor(global, env, &socket_reachable),
    }
}

/// Run `config init`.
fn run_init(
    global: &GlobalArgs,
    force: bool,
    inputs: &InitInputs<'_>,
) -> Result<RunOutput, CliError> {
    if inputs.uid == Some(0) {
        return Err(CliError::Config(
            "refusing to run `sagemcom config init` as root; run it as the account that will use \
             the configuration"
                .to_owned(),
        ));
    }
    let path = resolve_path(global, inputs.env)?;
    if path.exists() && !force {
        return Err(CliError::Config(format!(
            "configuration file {} already exists; pass --force to overwrite it",
            path.display()
        )));
    }
    let document = template::render(&Config::default());
    save::write_atomic(&path, document.as_bytes()).map_err(|error| save_error(&path, &error))?;
    Ok(RunOutput {
        text: init_text(&path),
        warnings: Vec::new(),
        exit_code: 0,
    })
}

/// Build the `config init` report.
fn init_text(path: &Path) -> String {
    format!(
        "wrote {}\nset the modem settings before the first run:\n  sagemcom config set modem.host \
         <host>\n  sagemcom config set modem.user <user>\n  sagemcom config set \
         {PASSWORD_KEY} --stdin\n",
        path.display()
    )
}

/// Run `config path`.
fn run_path(
    global: &GlobalArgs,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<RunOutput, CliError> {
    let path = resolve_path(global, env)?;
    let state = if path.exists() { "present" } else { "absent" };
    Ok(RunOutput {
        text: format!("{} ({state})\n", path.display()),
        warnings: Vec::new(),
        exit_code: 0,
    })
}

/// Run `config list`.
fn run_list(
    global: &GlobalArgs,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<RunOutput, CliError> {
    let (_path, config) = load_existing(global, env)?;
    let entries = list_entries(&config, global.show_secrets)?;
    let text = match global.output {
        None => plain_lines(&entries),
        Some(_format) => {
            finish(
                &entries_object(&entries),
                Vec::new(),
                &group_options(global),
            )?
            .text
        }
    };
    Ok(RunOutput {
        text,
        warnings: Vec::new(),
        exit_code: 0,
    })
}

/// Read every leaf with the chosen secret policy.
fn list_entries(config: &Config, reveal_secrets: bool) -> Result<Vec<(String, Value)>, CliError> {
    keys::list(config)
        .into_iter()
        .map(|(key, _value)| {
            let options = GetOptions { reveal_secrets };
            let value = keys::get_with_options(config, &key, options)
                .map_err(|error| key_cli_error(&error))?;
            Ok((key, value))
        })
        .collect()
}

/// Render one entry per line as `key = value`.
fn plain_lines(entries: &[(String, Value)]) -> String {
    let mut text = String::new();
    for (key, value) in entries {
        text.push_str(key);
        text.push_str(" = ");
        text.push_str(&scalar_text(value));
        text.push('\n');
    }
    text
}

/// Build one object that maps each dotted key to its value.
fn entries_object(entries: &[(String, Value)]) -> Value {
    let object: Map<String, Value> = entries
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Value::Object(object)
}

/// Render one value as plain text: a string without quotes, anything else as
/// compact JSON.
fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Run `config get`.
fn run_get(
    global: &GlobalArgs,
    key: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<RunOutput, CliError> {
    let (_path, config) = load_existing(global, env)?;
    let options = GetOptions {
        reveal_secrets: global.show_secrets,
    };
    let value = match keys::get_with_options(&config, key, options) {
        Ok(value) => value,
        Err(KeyError::Unknown { .. }) => return Err(unknown_key_error(key, &config)),
        Err(error) => return Err(key_cli_error(&error)),
    };
    let text = match global.output {
        None => format!("{}\n", scalar_text(&value)),
        Some(_format) => finish(&value, Vec::new(), &group_options(global))?.text,
    };
    Ok(RunOutput {
        text,
        warnings: Vec::new(),
        exit_code: 0,
    })
}

/// Build the usage error for one unknown key, with a cheap near match.
fn unknown_key_error(key: &str, config: &Config) -> CliError {
    let matches = near_matches(key, &keys::list(config));
    if matches.is_empty() {
        CliError::Usage(format!(
            "unknown configuration key `{key}`; run `sagemcom config list` to see every key"
        ))
    } else {
        CliError::Usage(format!(
            "unknown configuration key `{key}`; did you mean {}?",
            matches.join(", ")
        ))
    }
}

/// Return the keys of the same section that an unknown key probably meant.
fn near_matches(key: &str, entries: &[(String, Value)]) -> Vec<String> {
    let section = key.split('.').next().unwrap_or_default();
    let prefix = format!("{section}.");
    entries
        .iter()
        .map(|(name, _value)| name)
        .filter(|name| name.starts_with(&prefix))
        .take(MAX_NEAR_MATCHES)
        .cloned()
        .collect()
}

/// Run `config set`, reading the value from standard input when asked.
async fn run_set(
    global: &GlobalArgs,
    request: SetRequest<'_>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<RunOutput, CliError> {
    let value = match (request.value, request.stdin) {
        (Some(value), false) => value,
        (None, true) => read_stdin()?,
        (Some(_value), true) => {
            return Err(CliError::Usage(
                "pass a value or --stdin, not both".to_owned(),
            ));
        }
        (None, false) => {
            return Err(CliError::Usage(format!(
                "`sagemcom config set {}` needs a value; pass <value> or --stdin (use --stdin for \
                 {PASSWORD_KEY})",
                request.key
            )));
        }
    };
    let resolved = SetValue {
        key: request.key,
        value,
    };
    set_value(global, &resolved, env).await
}

/// Read one value from standard input and trim one trailing newline.
fn read_stdin() -> Result<String, CliError> {
    let mut buffer = String::new();
    std::io::stdin()
        .read_to_string(&mut buffer)
        .map_err(|error| CliError::Config(format!("cannot read standard input: {error}")))?;
    Ok(trim_one_newline(&buffer))
}

/// Remove one trailing `\n` or `\r\n` from one value.
fn trim_one_newline(text: &str) -> String {
    let trimmed = text.strip_suffix('\n').unwrap_or(text);
    trimmed.strip_suffix('\r').unwrap_or(trimmed).to_owned()
}

/// Change one value, save the file and ask a running daemon to reload.
async fn set_value(
    global: &GlobalArgs,
    request: &SetValue<'_>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<RunOutput, CliError> {
    let path = resolve_path(global, env)?;
    if !path.exists() {
        return Err(CliError::Config(format!(
            "cannot write {}: the file does not exist; run `sagemcom config init` first",
            path.display()
        )));
    }
    let mut config = config::read_config(&path)?;
    keys::set_partial(&mut config, request.key, &request.value)
        .map_err(|error| set_key_error(&path, &error))?;
    let document = template::render(&config);
    save::write_atomic(&path, document.as_bytes()).map_err(|error| save_error(&path, &error))?;
    let mut warnings = Vec::new();
    if let Some(message) = reload_daemon(&config, env).await {
        warnings.push(message);
    }
    let shown = keys::get(&config, request.key).map_err(|error| key_cli_error(&error))?;
    Ok(RunOutput {
        text: format!("{} = {}\n", request.key, scalar_text(&shown)),
        warnings,
        exit_code: 0,
    })
}

/// Ask a running daemon to re-read the file, and ignore an absent socket.
async fn reload_daemon(config: &Config, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let timeout = connection_timeout(&config.connection).ok()?;
    let socket = daemon_client::resolve_socket_path(&config.control.socket_path, env).ok()?;
    let client = DaemonClient::new(socket, timeout).ok()?;
    reload_message(client.post_empty(DAEMON_RELOAD_PATH).await)
}

/// Build the warning that one reload reply earns, or `None` for a quiet run.
fn reload_message(result: Result<Value, DaemonError>) -> Option<String> {
    match result {
        Ok(value) => {
            let fields = restart_fields(&value);
            (!fields.is_empty())
                .then(|| format!("restart the daemon to apply: {}", fields.join(", ")))
        }
        Err(DaemonError::Transport(_)) => None,
        Err(error) => Some(format!(
            "the configuration was saved but the daemon did not reload it: {error}"
        )),
    }
}

/// Read the `restart_required` list from one reload reply.
fn restart_fields(value: &Value) -> Vec<String> {
    value
        .get("restart_required")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Run `config migrate`.
fn run_migrate(
    global: &GlobalArgs,
    request: &MigrateRequest<'_>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<RunOutput, CliError> {
    let path = resolve_path(global, env)?;
    let directory = match request.from {
        Some(directory) => directory.to_path_buf(),
        None => config_directory(&path)?,
    };
    let cli_text = read_optional(&directory.join(migrate::CLI_FILE))?;
    let daemon_text = read_optional(&directory.join(migrate::DAEMON_FILE))?;
    if cli_text.is_none() && daemon_text.is_none() {
        return Err(CliError::Config(format!(
            "cannot migrate: neither {} nor {} exists in {}; pass --from <dir> that holds the old \
             files",
            migrate::CLI_FILE,
            migrate::DAEMON_FILE,
            directory.display()
        )));
    }
    let password = match request.import_env_file {
        Some(env_path) => read_env_password(env_path)?,
        None => None,
    };
    let migration = migrate::migrate(
        cli_text.as_deref(),
        daemon_text.as_deref(),
        password.as_deref(),
    )
    .map_err(|error| CliError::Config(format!("cannot migrate: {error}")))?;
    if path.exists() && !request.force {
        return Err(CliError::Config(format!(
            "configuration file {} already exists; pass --force to overwrite it",
            path.display()
        )));
    }
    let document = template::render(&migration.config);
    save::write_atomic(&path, document.as_bytes()).map_err(|error| save_error(&path, &error))?;
    Ok(RunOutput {
        text: migrate_text(&path, &migration),
        warnings: Vec::new(),
        exit_code: 0,
    })
}

/// Return the directory that holds one configuration path.
fn config_directory(path: &Path) -> Result<PathBuf, CliError> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            CliError::Config(format!(
                "cannot find the configuration directory of {}; pass --from <dir>",
                path.display()
            ))
        })
}

/// Read one optional file, treating a missing file as absent.
fn read_optional(path: &Path) -> Result<Option<String>, CliError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(CliError::Config(format!(
            "cannot read {}: {error}; pass --from <dir>",
            path.display()
        ))),
    }
}

/// Read the password from one environment file.
fn read_env_password(path: &Path) -> Result<Option<String>, CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        CliError::Config(format!(
            "cannot read {}: {error}; pass --import-env-file <path>",
            path.display()
        ))
    })?;
    Ok(migrate::parse_env_file(&text))
}

/// Build the `config migrate` report.
fn migrate_text(path: &Path, migration: &Migration) -> String {
    let mut text = format!("wrote {}\n", path.display());
    push_line(&mut text, "carried", &joined(&migration.carried));
    push_line(&mut text, "dropped", &joined(&migration.dropped));
    push_line(&mut text, "added", &joined(&migration.added));
    if migration.config.modem.password.expose().is_empty() {
        text.push_str(
            "modem.password is still empty; run `sagemcom config set modem.password --stdin`\n",
        );
    }
    text
}

/// Append one `label: value` line.
fn push_line(text: &mut String, label: &str, value: &str) {
    text.push_str(label);
    text.push_str(": ");
    text.push_str(value);
    text.push('\n');
}

/// Join one report list, or name the empty case.
fn joined(items: &[String]) -> String {
    if items.is_empty() {
        "(none)".to_owned()
    } else {
        items.join(", ")
    }
}

/// Run `config doctor` and report every check.
fn run_doctor(
    global: &GlobalArgs,
    env: &dyn Fn(&str) -> Option<String>,
    reachable: &dyn Fn(&Path) -> bool,
) -> Result<RunOutput, CliError> {
    let path = resolve_path(global, env)?;
    let report = DoctorReport::build(&path, env, reachable);
    Ok(RunOutput {
        text: report.text(&path),
        warnings: Vec::new(),
        exit_code: report.exit_code(),
    })
}

/// Select whether a failed check reports a configuration or a reachability
/// problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Severity {
    /// Report a configuration problem, which exits 8.
    Config,
    /// Report a socket that no daemon answers, which exits 5.
    Reach,
}

/// Hold one checklist line.
#[derive(Debug)]
struct Check {
    /// Set the line name.
    name: &'static str,
    /// Set the problem, or `None` when the check passed.
    problem: Option<String>,
    /// Select the failure class.
    severity: Severity,
}

impl Check {
    /// Report a check that passed.
    fn ok(name: &'static str, severity: Severity) -> Self {
        Self {
            name,
            problem: None,
            severity,
        }
    }

    /// Report a check that failed.
    fn failed(name: &'static str, severity: Severity, problem: String) -> Self {
        Self {
            name,
            problem: Some(problem),
            severity,
        }
    }

    /// Return whether the check passed.
    fn is_ok(&self) -> bool {
        self.problem.is_none()
    }
}

/// Hold the full checklist.
#[derive(Debug)]
struct DoctorReport {
    /// Hold each line in report order.
    checks: Vec<Check>,
}

impl DoctorReport {
    /// Build the checklist for one configuration path.
    fn build(
        path: &Path,
        env: &dyn Fn(&str) -> Option<String>,
        reachable: &dyn Fn(&Path) -> bool,
    ) -> Self {
        let mut checks = Vec::new();
        let Some(config) = read_checked_config(path, &mut checks) else {
            return Self { checks };
        };
        checks.extend(config_checks(&config, env, reachable));
        Self { checks }
    }

    /// Return the process exit code: 8 for a configuration problem, else 5 for
    /// an unreachable socket, else 0.
    fn exit_code(&self) -> u8 {
        if self
            .checks
            .iter()
            .any(|check| !check.is_ok() && check.severity == Severity::Config)
        {
            return EXIT_CONFIG;
        }
        if self.checks.iter().any(|check| !check.is_ok()) {
            return EXIT_NETWORK;
        }
        0
    }

    /// Render the checklist, one line per check.
    fn text(&self, path: &Path) -> String {
        let mut text = format!("config doctor: {}\n", path.display());
        for check in &self.checks {
            match &check.problem {
                None => {
                    text.push_str("ok   ");
                    text.push_str(check.name);
                    text.push('\n');
                }
                Some(problem) => {
                    text.push_str("FAIL ");
                    text.push_str(check.name);
                    text.push_str(": ");
                    text.push_str(problem);
                    text.push('\n');
                }
            }
        }
        text
    }
}

/// Collect the file checks, then parse the file for the value checks.
fn read_checked_config(path: &Path, checks: &mut Vec<Check>) -> Option<Config> {
    let metadata = match file_metadata(path) {
        Ok(metadata) => metadata,
        Err(check) => {
            checks.push(check);
            return None;
        }
    };
    checks.push(Check::ok("config file", Severity::Config));
    checks.push(mode_check(path, &metadata));
    checks.push(parent_mode_check(path));
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            checks.push(Check::failed(
                "configuration values",
                Severity::Config,
                format!("cannot read {}: {error}", path.display()),
            ));
            return None;
        }
    };
    match load::parse(&text) {
        Ok(config) => Some(config),
        Err(error) => {
            checks.push(Check::failed(
                "configuration values",
                Severity::Config,
                format!(
                    "invalid configuration {}: {error}; correct the file",
                    path.display()
                ),
            ));
            None
        }
    }
}

/// Return the file metadata, or the failed check that names the path.
fn file_metadata(path: &Path) -> Result<std::fs::Metadata, Check> {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(metadata),
        Ok(_metadata) => Err(Check::failed(
            "config file",
            Severity::Config,
            format!(
                "{} is not a regular file; set --config to a {} file",
                path.display(),
                template::FILE_NAME
            ),
        )),
        Err(_error) => Err(Check::failed(
            "config file",
            Severity::Config,
            format!(
                "{} does not exist; run `sagemcom config init`",
                path.display()
            ),
        )),
    }
}

/// Build the checks that need a parsed configuration.
fn config_checks(
    config: &Config,
    env: &dyn Fn(&str) -> Option<String>,
    reachable: &dyn Fn(&Path) -> bool,
) -> Vec<Check> {
    let mut checks = vec![required_check(config), values_check(config)];
    match daemon_client::resolve_socket_path(&config.control.socket_path, env) {
        Ok(socket) => {
            checks.push(socket_parent_check(&socket));
            checks.push(grant_check(config, &socket));
            checks.push(reachability_check(&socket, reachable));
        }
        Err(error) => {
            checks.push(Check::failed(
                "control socket",
                Severity::Config,
                format!("{error}; run `sagemcom config set control.socket_path <path>`"),
            ));
            checks.push(Check::failed(
                "daemon socket",
                Severity::Reach,
                "cannot resolve the control socket path".to_owned(),
            ));
        }
    }
    checks.push(service_check(env));
    checks
}

/// Check the configuration file mode.
fn mode_check(path: &Path, metadata: &std::fs::Metadata) -> Check {
    let mode = metadata.permissions().mode() & 0o777;
    if mode == FILE_MODE {
        return Check::ok("config file mode", Severity::Config);
    }
    Check::failed(
        "config file mode",
        Severity::Config,
        format!(
            "mode {mode:03o} for {}; run `chmod 600 {}`",
            path.display(),
            path.display()
        ),
    )
}

/// Check that the configuration directory is private.
fn parent_mode_check(path: &Path) -> Check {
    let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    else {
        return Check::ok("config directory mode", Severity::Config);
    };
    match std::fs::metadata(parent) {
        Ok(metadata) => {
            let mode = metadata.permissions().mode() & 0o777;
            if mode & GROUP_AND_OTHER == 0 {
                Check::ok("config directory mode", Severity::Config)
            } else {
                Check::failed(
                    "config directory mode",
                    Severity::Config,
                    format!(
                        "{} grants group or other access (mode {mode:03o}); run `chmod 700 {}`",
                        parent.display(),
                        parent.display()
                    ),
                )
            }
        }
        Err(error) => Check::failed(
            "config directory mode",
            Severity::Config,
            format!("cannot read {}: {error}", parent.display()),
        ),
    }
}

/// Check that the three required keys are set.
fn required_check(config: &Config) -> Check {
    let missing: Vec<&str> = REQUIRED_KEYS
        .iter()
        .copied()
        .filter(|key| key_is_empty(config, key))
        .collect();
    if missing.is_empty() {
        return Check::ok("required keys", Severity::Config);
    }
    Check::failed(
        "required keys",
        Severity::Config,
        format!(
            "{} is empty; run `sagemcom config set <key> <value>` (use --stdin for {PASSWORD_KEY})",
            missing.join(", ")
        ),
    )
}

/// Return whether one dotted key holds an empty string.
fn key_is_empty(config: &Config, key: &str) -> bool {
    keys::get_with_options(config, key, GetOptions::default())
        .is_ok_and(|value| value.as_str().is_some_and(str::is_empty))
}

/// Check every value against the validation rules.
fn values_check(config: &Config) -> Check {
    match validate::validate(config) {
        Ok(()) => Check::ok("configuration values", Severity::Config),
        Err(error) => Check::failed(
            "configuration values",
            Severity::Config,
            format!("{error}; run `sagemcom config set <key> <value>`"),
        ),
    }
}

/// Check that another user cannot write the socket parent.
fn socket_parent_check(socket: &Path) -> Check {
    let Some(parent) = socket
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    else {
        return Check::ok("control socket", Severity::Config);
    };
    match std::fs::metadata(parent) {
        Ok(metadata) => {
            let mode = metadata.permissions().mode() & 0o777;
            if mode & GROUP_OR_OTHER_WRITE == 0 {
                Check::ok("control socket", Severity::Config)
            } else {
                Check::failed(
                    "control socket",
                    Severity::Config,
                    format!(
                        "the parent {} lets group or other users write it (mode {mode:03o}); run \
                         `chmod go-w {}`",
                        parent.display(),
                        parent.display()
                    ),
                )
            }
        }
        // The daemon creates a missing parent with mode 0700.
        Err(error) if error.kind() == ErrorKind::NotFound => {
            Check::ok("control socket", Severity::Config)
        }
        Err(error) => Check::failed(
            "control socket",
            Severity::Config,
            format!("cannot read the mode of {}: {error}", parent.display()),
        ),
    }
}

/// Check the macOS Local Network grant marker.
///
/// Phase 6 changes the marker format, so it is read in this one function. The
/// current marker is a Unix timestamp beside the socket.
#[cfg(target_os = "macos")]
fn grant_check(config: &Config, socket: &Path) -> Check {
    if !config.daemon.require_local_network_grant {
        return Check::ok("local network grant", Severity::Config);
    }
    let Some(parent) = socket
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    else {
        return Check::failed(
            "local network grant",
            Severity::Config,
            "cannot find the socket directory; set `control.socket_path` to an absolute path"
                .to_owned(),
        );
    };
    let marker = parent.join(GRANT_MARKER);
    match std::fs::read_to_string(&marker) {
        Ok(text) if text.trim().parse::<i64>().is_ok() => {
            Check::ok("local network grant", Severity::Config)
        }
        Ok(_text) => Check::failed(
            "local network grant",
            Severity::Config,
            format!(
                "the grant record {} is not a timestamp; run `sagemcom-daemon authorize`",
                marker.display()
            ),
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => Check::failed(
            "local network grant",
            Severity::Config,
            format!(
                "no grant record at {}; run `sagemcom-daemon authorize`",
                marker.display()
            ),
        ),
        Err(error) => Check::failed(
            "local network grant",
            Severity::Config,
            format!("cannot read {}: {error}", marker.display()),
        ),
    }
}

/// Report that Linux needs no grant.
#[cfg(not(target_os = "macos"))]
fn grant_check(_config: &Config, _socket: &Path) -> Check {
    Check::ok(
        "local network grant (not required on this platform)",
        Severity::Config,
    )
}

/// Check that the launch agent or the systemd unit is installed.
#[cfg(target_os = "macos")]
fn service_check(env: &dyn Fn(&str) -> Option<String>) -> Check {
    let Some(home) = home_path(env) else {
        return Check::failed(
            "service unit",
            Severity::Config,
            "cannot find HOME; set HOME so the LaunchAgent path resolves".to_owned(),
        );
    };
    let path = home.join("Library/LaunchAgents").join(PLIST_FILE);
    service_path_check(&path)
}

/// Check that the systemd unit is installed.
#[cfg(not(target_os = "macos"))]
fn service_check(env: &dyn Fn(&str) -> Option<String>) -> Check {
    let Some(home) = home_path(env) else {
        return Check::failed(
            "service unit",
            Severity::Config,
            "cannot find HOME; set HOME so the systemd unit path resolves".to_owned(),
        );
    };
    let path = env("XDG_CONFIG_HOME")
        .filter(|directory| !directory.is_empty())
        .map_or_else(
            || home.join(".config/systemd/user"),
            |directory| Path::new(&directory).join("systemd/user"),
        )
        .join(UNIT_FILE);
    service_path_check(&path)
}

/// Report whether one service file exists.
fn service_path_check(path: &Path) -> Check {
    if path.exists() {
        return Check::ok("service unit", Severity::Config);
    }
    Check::failed(
        "service unit",
        Severity::Config,
        format!(
            "no service file at {}; run `sagemcom-daemon install`",
            path.display()
        ),
    )
}

/// Return the home directory when the environment supplies one.
fn home_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Check whether a daemon answers on the control socket.
fn reachability_check(socket: &Path, reachable: &dyn Fn(&Path) -> bool) -> Check {
    if reachable(socket) {
        return Check::ok("daemon socket", Severity::Reach);
    }
    Check::failed(
        "daemon socket",
        Severity::Reach,
        format!(
            "cannot reach {}; start the daemon with `sagemcom-daemon start`",
            socket.display()
        ),
    )
}

/// Return whether one Unix socket accepts a connection.
fn socket_reachable(path: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(path).is_ok()
}

/// Return the process effective user identifier.
fn current_uid() -> Option<u32> {
    let output = std::process::Command::new("id").arg("-u").output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    text.trim().parse::<u32>().ok()
}

/// Resolve the configuration path from the flag and the environment.
fn resolve_path(
    global: &GlobalArgs,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf, CliError> {
    config::resolve_path(global.config.as_deref(), env)
}

/// Load the one configuration that one command reads.
///
/// The values are parsed but not validated, so `list` and `get` still work on
/// a new file whose required keys are not set yet.
fn load_existing(
    global: &GlobalArgs,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(PathBuf, Config), CliError> {
    let path = resolve_path(global, env)?;
    let config = config::read_config(&path)?;
    Ok((path, config))
}

/// Map one key error that a read reports.
fn key_cli_error(error: &KeyError) -> CliError {
    let text = error.to_string();
    match error {
        KeyError::Unknown { .. } => CliError::Usage(text),
        KeyError::Invalid { .. } => CliError::Config(text),
    }
}

/// Map one key error that a write reports.
fn set_key_error(path: &Path, error: &KeyError) -> CliError {
    match error {
        KeyError::Unknown { .. } => key_cli_error(error),
        KeyError::Invalid { .. } => CliError::Config(format!(
            "invalid configuration {}: {error}; the file is unchanged",
            path.display()
        )),
    }
}

/// Map one save error to a configuration error that names the file.
fn save_error(path: &Path, error: &save::SaveError) -> CliError {
    CliError::Config(format!(
        "cannot write {}: {error}; check the file and directory permissions",
        path.display()
    ))
}

/// Build the output options of the configuration group.
///
/// No configuration is loaded yet, so the format falls back to the schema
/// default and the filters stay empty.
fn group_options(global: &GlobalArgs) -> OutputOptions {
    OutputOptions {
        format: global
            .output
            .unwrap_or_else(|| format_from_config(Config::default().output.format)),
        fields: Vec::new(),
        where_: Vec::new(),
        limit: None,
        show_secrets: global.show_secrets,
    }
}

#[cfg(test)]
mod tests;
