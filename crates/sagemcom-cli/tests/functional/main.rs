// SPDX-License-Identifier: MIT

//! Check the help, usage and error paths of the built `sagemcom` binary.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use sagemcom_config::{Config, HiddenString, template};

#[path = "../support/mod.rs"]
#[expect(
    dead_code,
    unreachable_pub,
    reason = "the functional tests use part of the shared fake modem surface"
)]
mod support;

mod config;

use support::{FakeModem, Fixture};

/// Set the ten oracle groups plus the daemon control group that the root registers.
const GROUP_NAMES: [&str; 11] = [
    "host", "wifi", "dhcp", "portfw", "dmz", "upnp", "firewall", "ddns", "diag", "system", "daemon",
];

/// Set the output flags that the root registers.
const OUTPUT_FLAGS: [&str; 8] = [
    "--output",
    "--fields",
    "--where",
    "--limit",
    "--show-secrets",
    "--dry-run",
    "--yes",
    "--no-cache",
];

/// Return the group names that one help text lists at the start of a line.
fn groups_in_help(help: &str) -> Vec<&'static str> {
    GROUP_NAMES
        .iter()
        .copied()
        .filter(|name| help.contains(&format!("\n  {name}")))
        .collect()
}

/// Return the output flags that one help text lists.
fn flags_in_help(help: &str) -> Vec<&'static str> {
    OUTPUT_FLAGS
        .iter()
        .copied()
        .filter(|flag| help.contains(flag))
        .collect()
}

/// Write one `config.toml` under `<root>/sagemcom` with mode 0600.
///
/// The file names a socket under the same 0700 root, so validation never reads
/// a developer directory.
fn write_cli_config(
    root: &Path,
    password: &str,
    min_request_interval_ms: u64,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let mut config = Config::default();
    "192.0.2.1".clone_into(&mut config.modem.host);
    "admin".clone_into(&mut config.modem.user);
    config.modem.password = HiddenString::from(password);
    config.connection.min_request_interval_ms = min_request_interval_ms;
    config.control.socket_path = root.join("daemon.sock").to_string_lossy().into_owned();
    let directory = root.join("sagemcom");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(template::FILE_NAME);
    sagemcom_config::save::write_atomic(&path, template::render(&config).as_bytes())?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

/// Build one CLI command with a private HOME, config root and cache root.
///
/// Keep the returned `TempDir` alive for the whole run. The CLI then reads no
/// developer session cache and no developer configuration file, so a cached
/// session can never replace the fake modem reply that a test asserts.
fn isolated_command() -> Result<(tempfile::TempDir, Command), Box<dyn std::error::Error>> {
    let home = tempfile::TempDir::new()?;
    write_cli_config(home.path(), "fixture-input", 0)?;
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path())
        .env("XDG_CACHE_HOME", home.path());
    Ok((home, command))
}

/// Return the group names whose `--help` exits zero.
fn groups_with_help_exit_zero() -> Result<Vec<&'static str>, Box<dyn std::error::Error>> {
    let mut passed = Vec::new();
    for group in GROUP_NAMES {
        let (_home, mut command) = isolated_command()?;
        let output = command.args([group, "--help"]).output()?;
        if output.status.code() == Some(0) {
            passed.push(group);
        }
    }
    Ok(passed)
}

#[test]
fn test_cli_root_help_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_home, mut command) = isolated_command()?;

    // Act
    let output = command.arg("--help").output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_cli_root_help_lists_global_flags() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_home, mut command) = isolated_command()?;

    // Act
    let output = command.arg("--help").output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert!(stdout.contains("--host"));
    assert!(stdout.contains("--user"));
    assert!(stdout.contains("--password"));
    assert!(stdout.contains("--config"));
    Ok(())
}

#[test]
fn test_cli_get_help_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_home, mut command) = isolated_command()?;

    // Act
    let output = command.args(["get", "--help"]).output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_cli_get_help_shows_the_xpath_argument() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_home, mut command) = isolated_command()?;

    // Act
    let output = command.args(["get", "--help"]).output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert!(stdout.contains("XPATH"));
    Ok(())
}

#[test]
fn test_cli_unknown_flag_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_home, mut command) = isolated_command()?;

    // Act
    let output = command.args(["--bogus"]).output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    Ok(())
}

#[test]
fn test_cli_refused_connection_exits_five() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_home, mut command) = isolated_command()?;
    command.args([
        "--output",
        "json",
        "--host",
        "http://127.0.0.1:1",
        "--password",
        "fixture-input",
        "get",
        "Device/DeviceInfo/SerialNumber",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(output.stdout.as_slice(), b"");
    assert!(output.stderr.ends_with(b"\n"));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("network")
    );
    Ok(())
}

#[test]
fn test_cli_auth_error_exits_three() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_login_reply(Fixture::LoginAuthError);
    let url = modem.url();
    let password = "fixture-input"; // ggignore — non-secret test fixture
    let (_home, mut command) = isolated_command()?;
    command.args([
        "--output",
        "json",
        "--host",
        url.as_str(),
        "--password",
        password,
        "get",
        "Device/DeviceInfo/SerialNumber",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_eq!(
        output.stderr.as_slice(),
        b"{\"error\":{\"type\":\"auth\",\"message\":\"XMO_AUTHENTICATION_ERR\"}}\n"
    );
    assert!(output.stderr.is_ascii());
    assert!(!String::from_utf8_lossy(&output.stderr).contains(password));
    Ok(())
}

#[test]
fn test_cli_empty_config_password_exits_eight() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `modem.password` is required, so an empty value is a
    // configuration error before any request.
    let home = tempfile::TempDir::new()?;
    write_cli_config(home.path(), "", 0)?;
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .args([
            "--output",
            "json",
            "--host",
            "http://127.0.0.1:1",
            "get",
            "Device/DeviceInfo/SerialNumber",
        ])
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path());

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(8));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("config")
    );
    let message = envelope
        .pointer("/error/message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    assert!(message.contains("modem.password"));
    assert!(message.contains("sagemcom config set modem.password --stdin"));
    Ok(())
}

#[test]
fn test_cli_root_help_lists_eleven_groups() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_home, mut command) = isolated_command()?;

    // Act
    let output = command.arg("--help").output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(groups_in_help(&stdout), GROUP_NAMES.to_vec());
    Ok(())
}

#[test]
fn test_cli_root_help_lists_output_flags() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_home, mut command) = isolated_command()?;

    // Act
    let output = command.arg("--help").output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(flags_in_help(&stdout), OUTPUT_FLAGS.to_vec());
    Ok(())
}

#[test]
fn test_cli_group_help_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Act
    let passed = groups_with_help_exit_zero()?;

    // Assert
    assert_eq!(passed, GROUP_NAMES.to_vec());
    Ok(())
}

#[test]
fn test_cli_global_flag_after_subcommand() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_home, mut command) = isolated_command()?;

    // Act
    let output = command
        .args(["get", "Device/X", "--output", "json", "--help"])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_cli_removed_timeout_flag_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `connection.timeout_secs` owns the timeout now.
    let (_home, mut command) = isolated_command()?;

    // Act
    let output = command
        .args(["--timeout", "5", "get", "Device/X"])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    Ok(())
}

#[test]
fn test_cli_get_output_json_compact() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: explicit JSON is compact JSON plus one trailing newline.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();
    let (_home, mut command) = isolated_command()?;
    command.args([
        "--host",
        url.as_str(),
        "--password",
        "fixture-input", // ggignore — non-secret test fixture
        "--output",
        "json",
        "get",
        "Device/DeviceInfo",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout.as_slice(),
        b"{\"serial\":\"A1B2\",\"up\":true}\n"
    );
    assert_eq!(output.stderr.as_slice(), b"");
    Ok(())
}

#[test]
fn test_cli_get_output_jsonl() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: a non-list value is one compact JSON row.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();
    let (_home, mut command) = isolated_command()?;
    command.args([
        "--host",
        url.as_str(),
        "--password",
        "fixture-input", // ggignore — non-secret test fixture
        "--output",
        "jsonl",
        "get",
        "Device/DeviceInfo",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout.as_slice(),
        b"{\"serial\":\"A1B2\",\"up\":true}\n"
    );
    assert_eq!(output.stderr.as_slice(), b"");
    Ok(())
}

#[test]
fn test_cli_tz_is_pinned() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: one read with a timestamp string runs once with `TZ=UTC` and
    // once with a far-offset zone; the output must be byte-identical.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueTimestamp);
    let url = modem.url();
    let expected = b"{\"serial\":\"A1B2\",\"last_change\":\"2026-12-07T16:04:58Z\"}\n";

    let tz_read = |zone: &str| -> Result<std::process::Output, Box<dyn std::error::Error>> {
        let (_home, mut command) = isolated_command()?;
        command
            .args([
                "--host",
                url.as_str(),
                "--password",
                "fixture-input", // ggignore — non-secret test fixture
                "--output",
                "json",
                "get",
                "Device/DeviceInfo",
            ])
            .env("TZ", zone);
        Ok(command.output()?)
    };

    // Act
    let utc_output = tz_read("UTC")?;
    let offset_output = tz_read("Pacific/Kiritimati")?;

    // Assert
    assert_eq!(utc_output.status.code(), Some(0));
    assert_eq!(offset_output.status.code(), Some(0));
    assert_eq!(utc_output.stdout.as_slice(), expected);
    assert_eq!(
        offset_output.stdout.as_slice(),
        utc_output.stdout.as_slice()
    );
    Ok(())
}

#[test]
fn test_cli_get_output_pretty() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();
    let (_home, mut command) = isolated_command()?;
    command.args([
        "--host",
        url.as_str(),
        "--password",
        "fixture-input", // ggignore — non-secret test fixture
        "--output",
        "pretty",
        "get",
        "Device/DeviceInfo",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout.as_slice(),
        b"{\n  \"serial\": \"A1B2\",\n  \"up\": true\n}\n"
    );
    assert_eq!(output.stderr.as_slice(), b"");
    Ok(())
}

/// Set the password that the session tests pass on the command line.
const TEST_PASSWORD: &str = "fixture-input"; // ggignore — non-secret test fixture

/// Hold one XDG cache root that removes itself on drop.
struct TempCacheRoot {
    path: PathBuf,
}

impl TempCacheRoot {
    fn new(label: &str) -> Result<Self, std::io::Error> {
        let path = std::env::temp_dir().join(format!(
            "sagemcom-cli-functional-{}-{label}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn cache_dir(&self) -> PathBuf {
        self.path.join("sagemcom")
    }

    fn session_files(&self) -> Result<Vec<PathBuf>, std::io::Error> {
        let entries = match std::fs::read_dir(self.cache_dir()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut files = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("json") {
                files.push(path);
            }
        }
        Ok(files)
    }
}

impl Drop for TempCacheRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Return the arguments with an explicit JSON output format when none is set.
fn with_json_output<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let has_output = args.iter().any(|arg| {
        *arg == "-o"
            || *arg == "--output"
            || arg.starts_with("--output=")
            || arg
                .strip_prefix("-o")
                .is_some_and(|value| !value.is_empty())
    });
    if has_output {
        return args.to_vec();
    }
    let mut with_output: Vec<&'a str> = vec!["--output", "json"];
    with_output.extend_from_slice(args);
    with_output
}

/// Run the built binary with one private HOME and cache root.
fn run_cli(
    cache: &TempCacheRoot,
    args: &[&str],
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    run_cli_mode(cache, args, true)
}

/// Run the built binary with an explicit JSON switch.
fn run_cli_mode(
    cache: &TempCacheRoot,
    args: &[&str],
    json: bool,
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    // Keep the configuration in its own XDG root: the cache directory is
    // `<XDG_CACHE_HOME>/sagemcom`, so sharing one root would make the config file
    // look like a cache entry.
    let config_home = cache.path().join("config-home");
    write_cli_config(&config_home, TEST_PASSWORD, 0)?;
    let mut command = Command::cargo_bin("sagemcom")?;
    let args = if json {
        with_json_output(args)
    } else {
        args.to_vec()
    };
    command
        .env("HOME", cache.path())
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_CACHE_HOME", cache.path())
        .args(args);
    Ok(command.output()?)
}

/// Run `login` against one fake modem.
fn run_login(
    cache: &TempCacheRoot,
    url: &str,
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    run_cli(
        cache,
        &[
            "--host",
            url,
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "login",
        ],
    )
}

/// Run `get` for one xpath against one fake modem.
fn run_get(
    cache: &TempCacheRoot,
    url: &str,
    xpath: &str,
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    run_cli(
        cache,
        &[
            "--host",
            url,
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "get",
            xpath,
        ],
    )
}

/// Count the recorded actions that carry one method.
///
/// A multi-action read sends one request with several actions, so the count
/// scans every action of every request, not just the first.
fn count_method(recorded: &[support::RecordedRequest], method: &str) -> usize {
    recorded
        .iter()
        .flat_map(|request| &request.methods)
        .filter(|recorded| recorded.as_str() == method)
        .count()
}

/// Count the recorded write actions that this phase must never send.
fn count_writes(recorded: &[support::RecordedRequest]) -> usize {
    recorded
        .iter()
        .flat_map(|request| &request.methods)
        .filter(|method| {
            matches!(
                method.as_str(),
                "setValue" | "addChild" | "deleteChild" | "reinitialize"
            )
        })
        .count()
}

/// Return the request id of one cached session object.
fn request_id(session: &serde_json::Value) -> i64 {
    session
        .get("request_id")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_default()
}

/// Return the one cached session object, or an error when it is missing.
fn cached_session(cache: &TempCacheRoot) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let files = cache.session_files()?;
    let path = files.first().ok_or("the session file is missing")?;
    let text = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

/// Start one fake modem on a multi-thread runtime.
fn start_modem() -> Result<(tokio::runtime::Runtime, FakeModem), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let modem = runtime.block_on(FakeModem::start())?;
    Ok((runtime, modem))
}

#[test]
fn test_login_output_bytes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("login-output")?;

    // Act
    let output = run_cli(
        &cache,
        &[
            "--host",
            url.as_str(),
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "login",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout.as_slice(),
        format!("{{\"ok\":true,\"host\":\"{url}\",\"user\":\"admin\",\"session_id\":12345}}\n")
            .as_bytes()
    );
    assert_eq!(output.stderr.as_slice(), b"");
    Ok(())
}

#[test]
fn test_login_failed_exits_three_and_writes_no_cache() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_login_reply(Fixture::LoginAuthError);
    let url = modem.url();
    let cache = TempCacheRoot::new("login-failed")?;

    // Act
    let output = run_cli(
        &cache,
        &[
            "--host",
            url.as_str(),
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "login",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_eq!(
        output.stderr.as_slice(),
        b"{\"error\":{\"type\":\"auth\",\"message\":\"XMO_AUTHENTICATION_ERR\"}}\n"
    );
    assert_eq!(cache.session_files()?, Vec::<PathBuf>::new());
    assert!(cache.cache_dir().join("cache.key").exists());
    Ok(())
}

#[test]
fn test_logout_clears_cache() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("logout")?;
    let login = run_cli(
        &cache,
        &[
            "--host",
            url.as_str(),
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "login",
        ],
    )?;
    assert_eq!(login.status.code(), Some(0));
    assert_eq!(cache.session_files()?.len(), 1);

    // Act
    let logout = run_cli(
        &cache,
        &[
            "--host",
            url.as_str(),
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "logout",
        ],
    )?;

    // Assert
    assert_eq!(logout.status.code(), Some(0));
    assert_eq!(logout.stdout.as_slice(), b"{\"ok\":true}\n");
    assert_eq!(logout.stderr.as_slice(), b"");
    assert_eq!(cache.session_files()?.len(), 0);
    Ok(())
}

#[test]
fn test_logout_without_cache_still_ok() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — an empty cache root holds no session to log out.
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("logout-empty")?;

    // Act
    let logout = run_cli(
        &cache,
        &[
            "--host",
            url.as_str(),
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "logout",
        ],
    )?;

    // Assert
    assert_eq!(logout.status.code(), Some(0));
    assert_eq!(logout.stdout.as_slice(), b"{\"ok\":true}\n");
    assert_eq!(logout.stderr.as_slice(), b"");
    assert_eq!(cache.session_files()?.len(), 0);
    assert_eq!(runtime.block_on(modem.recording()).len(), 0);
    Ok(())
}

#[test]
fn test_logout_server_error_is_swallowed_and_clears_cache() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange — a stored session, then HTTP 500 on the `logOut` request.
    let (runtime, mut modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("logout-failure")?;
    let login = run_login(&cache, &url)?;
    assert_eq!(login.status.code(), Some(0));
    assert_eq!(cache.session_files()?.len(), 1);
    modem.set_logout_status(500);

    // Act
    let logout = run_cli(
        &cache,
        &[
            "--host",
            url.as_str(),
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "logout",
        ],
    )?;

    // Assert — the oracle swallows the failed `logOut` and still succeeds
    // (`client.py:237-243`); the cache is cleared first.
    assert_eq!(logout.status.code(), Some(0));
    assert_eq!(logout.stdout.as_slice(), b"{\"ok\":true}\n");
    assert_eq!(logout.stderr.as_slice(), b"");
    assert_eq!(cache.session_files()?.len(), 0);
    assert_eq!(
        count_method(&runtime.block_on(modem.recording()), "logOut"),
        1
    );
    Ok(())
}

#[test]
fn test_get_reuses_cached_session() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("get-reuses")?;
    let login = run_cli(
        &cache,
        &[
            "--host",
            url.as_str(),
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "login",
        ],
    )?;
    assert_eq!(login.status.code(), Some(0));

    // Act
    let get = run_cli(
        &cache,
        &[
            "--host",
            url.as_str(),
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "get",
            "Device/DeviceInfo",
        ],
    )?;

    // Assert
    assert_eq!(get.status.code(), Some(0));
    assert_eq!(get.stdout.as_slice(), b"\"UP\"\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        recorded
            .iter()
            .filter(|request| request.method == "logIn")
            .count(),
        1
    );
    assert_eq!(
        recorded
            .iter()
            .filter(|request| request.method == "getValue")
            .count(),
        1
    );
    Ok(())
}

#[test]
fn test_no_cache_skips_cache() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("no-cache")?;

    // Act
    let login = run_cli(
        &cache,
        &[
            "--host",
            url.as_str(),
            "--user",
            "admin",
            "--password",
            TEST_PASSWORD,
            "--no-cache",
            "login",
        ],
    )?;

    // Assert
    assert_eq!(login.status.code(), Some(0));
    assert_eq!(cache.session_files()?.len(), 0);
    assert!(!cache.cache_dir().exists());
    Ok(())
}

#[test]
fn test_bad_cache_key_disables_cache_and_still_succeeds() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange — 64 characters that are not hexadecimal, owner-only mode.
    let (_runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("bad-key")?;
    std::fs::create_dir_all(cache.cache_dir())?;
    let key_path = cache.cache_dir().join("cache.key");
    std::fs::write(&key_path, "z".repeat(64))?;
    std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))?;

    // Act — the command still runs against the fake modem.
    let login = run_login(&cache, &url)?;

    // Assert — the disabled cache warns on stderr and the command exits 0.
    assert_eq!(login.status.code(), Some(0));
    assert_eq!(
        login.stdout.as_slice(),
        format!("{{\"ok\":true,\"host\":\"{url}\",\"user\":\"admin\",\"session_id\":12345}}\n")
            .as_bytes()
    );
    assert_eq!(
        login.stderr.as_slice(),
        b"session cache disabled: the cache key is not valid hex\n"
    );
    assert_eq!(cache.session_files()?.len(), 0);
    Ok(())
}

#[test]
fn test_stale_cache_relogins() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("stale")?;
    let login = run_login(&cache, &url)?;
    assert_eq!(login.status.code(), Some(0));
    let before = cached_session(&cache)?;
    modem.set_invalid_session_once();

    // Act
    let get = run_get(&cache, &url, "Device/DeviceInfo")?;

    // Assert
    assert_eq!(get.status.code(), Some(0));
    assert_eq!(get.stdout.as_slice(), b"\"UP\"\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "logIn"), 2);
    assert_eq!(count_method(&recorded, "getValue"), 2);
    let after = cached_session(&cache)?;
    assert!(request_id(&after) > request_id(&before));
    Ok(())
}

/// Return the leaf arguments with the connection flags prepended.
fn leaf_args<'a>(url: &'a str, args: &[&'a str]) -> Vec<&'a str> {
    let mut command = vec![
        "--host",
        url,
        "--user",
        "admin",
        "--password",
        TEST_PASSWORD,
    ];
    command.extend_from_slice(args);
    command
}

/// Run one read leaf against one fake modem.
fn run_leaf(
    cache: &TempCacheRoot,
    url: &str,
    args: &[&str],
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    run_cli(cache, &leaf_args(url, args))
}

/// Run one leaf without the JSON output override.
fn run_leaf_human(
    cache: &TempCacheRoot,
    url: &str,
    args: &[&str],
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    run_cli_mode(cache, &leaf_args(url, args), false)
}

/// Return the parsed stdout of one run.
fn stdout_json(
    output: &std::process::Output,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    Ok(serde_json::from_slice(&output.stdout)?)
}

/// Return the object keys of one JSON object, sorted.
fn object_keys(value: &serde_json::Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .map(|object| object.keys().map(String::as_str).collect())
        .unwrap_or_default();
    keys.sort_unstable();
    keys
}

/// Set the expected compact stdout of the `status` leaf (`cli.py:515-555`).
const STATUS_STDOUT: &str = concat!(
    r#"{"model":"FAST3896","fw":"sw1.2.3","serial":"SER-1","uptime_s":3600,"reboots":7,"#,
    r#""cpu_pct":12,"mem_used_pct":75.0,"temp_c":42,"wan":{"status":"UP","ipv4":"203.0.113.7","#,
    r#""gw":"203.0.113.1","dns":"203.0.113.53","ipv6_prefix":["2001:db8::/56"]},"#,
    r#""fiber":{"status":"UP","rx_dbm":-19.8,"tx_dbm":3.2,"alarm":"NO_ALARM"},"#,
    r#""wifi":[{"alias":"RADIO2G4","ssid":"home","on":true,"status":"UP"}],"#,
    r#""hosts_active":1,"hosts_known":2}"#,
    "\n"
);

#[test]
fn test_cli_status() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::CliStatus);
    modem.set_get_reply_for(WAN_XPATH, Fixture::CliStatus);
    modem.set_get_reply_for(
        "Device/Optical/Interfaces/Interface[@uid=\"1\"]",
        Fixture::CliStatus,
    );
    modem.set_get_reply_for("Device/WiFi/SSIDs", Fixture::CliStatus);
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliStatus);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-status")?;

    // Act
    let output = run_leaf(&cache, &url, &["status"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), STATUS_STDOUT.as_bytes());
    assert_eq!(output.stderr.as_slice(), b"");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "getValue"), 5);
    assert_eq!(count_method(&recorded, "setValue"), 0);
    assert_eq!(
        recorded.iter().map(|request| request.action_count).max(),
        Some(5)
    );
    Ok(())
}

/// Set the expected compact stdout of `info` without `--processes`.
const INFO_STDOUT: &str = concat!(
    r#"{"ModelName":"FAST3896","SoftwareVersion":"sw1.2.3","SerialNumber":"SER-1","#,
    r#""UpTime":3600,"SimpleLogs":true,"Country":"CH","MemoryStatus":{"Total":200,"#,
    r#""Available":50},"CPUUsage":12,"Temperatures":[42]}"#,
    "\n"
);

#[test]
fn test_cli_info() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::CliInfo);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-info")?;

    // Act
    let output = run_leaf(&cache, &url, &["info"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), INFO_STDOUT.as_bytes());
    assert_eq!(
        count_method(&runtime.block_on(modem.recording()), "getValue"),
        1
    );
    Ok(())
}

/// Set the expected compact stdout of `info --processes`.
const INFO_PROCESSES_STDOUT: &str = concat!(
    r#"{"ModelName":"FAST3896","SoftwareVersion":"sw1.2.3","SerialNumber":"SER-1","#,
    r#""UpTime":3600,"SimpleLogs":true,"Country":"CH","MemoryStatus":{"Total":200,"#,
    r#""Available":50},"CPUUsage":12,"Temperatures":[42],"Processes":[{"PID":11,"#,
    r#""Command":"xmo","Size":100,"CPUTime":7,"State":"Running"},{"PID":12,"#,
    r#""Command":"ntpd","Size":200,"CPUTime":3,"State":"Sleeping"}]}"#,
    "\n"
);

#[test]
fn test_cli_info_processes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::CliInfo);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-info-processes")?;

    // Act
    let output = run_leaf(&cache, &url, &["info", "--processes"])?;

    // Assert — `--processes` adds no request: the aggregate carries the table.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), INFO_PROCESSES_STDOUT.as_bytes());
    assert_eq!(
        count_method(&runtime.block_on(modem.recording()), "getValue"),
        1
    );
    Ok(())
}

/// Set the expected compact stdout of `hosts` without flags.
const HOSTS_STDOUT: &str = concat!(
    r#"[{"uid":1,"name":"laptop","ip":"192.0.2.10","mac":"AA:BB:CC:00:00:01","#,
    r#""active":true,"link":"Ethernet:AA:BB:CC:00:00:01","src":"DHCP","type":"COMPUTER","#,
    r#""lease_s":3600},{"uid":3,"name":"AA:BB:CC:00:00:03","ip":null,"#,
    r#""mac":"AA:BB:CC:00:00:03","active":true,"link":"","src":"NONE","type":null,"#,
    r#""lease_s":null}]"#,
    "\n"
);

#[test]
fn test_cli_hosts() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliHosts);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-hosts")?;

    // Act
    let output = run_leaf(&cache, &url, &["hosts"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), HOSTS_STDOUT.as_bytes());
    Ok(())
}

#[test]
fn test_cli_hosts_all_includes_inactive() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliHosts);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-hosts-all")?;

    // Act
    let output = run_leaf(&cache, &url, &["hosts", "-a"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let rows = stdout_json(&output)?;
    let rows = rows.as_array().ok_or("hosts prints a list")?;
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows.get(1).and_then(|row| row.get("name")),
        Some(&serde_json::json!("printer"))
    );
    assert_eq!(
        rows.get(1).and_then(|row| row.get("active")),
        Some(&serde_json::json!(false))
    );
    assert_eq!(
        rows.get(1).and_then(|row| row.get("type")),
        Some(&serde_json::json!("PRINTER"))
    );
    Ok(())
}

#[test]
fn test_cli_hosts_raw_returns_full_objects() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliHosts);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-hosts-raw")?;

    // Act
    let output = run_leaf(&cache, &url, &["hosts", "--raw"])?;

    // Assert — the raw wire objects keep only the keys the router sent.
    assert_eq!(output.status.code(), Some(0));
    let rows = stdout_json(&output)?;
    let rows = rows.as_array().ok_or("hosts --raw prints a list")?;
    assert_eq!(rows.len(), 2);
    let first = rows.first().ok_or("one active host")?;
    assert_eq!(first.get("uid"), Some(&serde_json::json!(1)));
    assert_eq!(
        first.get("PhysAddress"),
        Some(&serde_json::json!("AA:BB:CC:00:00:01"))
    );
    assert_eq!(
        first.get("IPAddress"),
        Some(&serde_json::json!("192.0.2.10"))
    );
    assert_eq!(
        first.get("UserFriendlyName"),
        Some(&serde_json::json!("laptop"))
    );
    let second = rows.get(1).ok_or("the second active host")?;
    assert_eq!(
        object_keys(second),
        vec![
            "Active",
            "AddressSource",
            "LeaseTimeRemaining",
            "PhysAddress",
            "uid",
        ]
    );
    assert_eq!(second.get("IPAddress"), None);
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "getValue"), 1);
    let read = recorded
        .iter()
        .find(|request| request.method == "getValue")
        .ok_or("one getValue request")?;
    assert_eq!(
        read.request.pointer("/request/actions/0/options"),
        Some(&serde_json::json!({"capability-flags": {"interface": true}}))
    );
    Ok(())
}

#[test]
fn test_cli_hosts_missing_name_renders() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliHosts);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-hosts-missing-name")?;

    // Act
    let output = run_leaf(&cache, &url, &["hosts"])?;

    // Assert — the third host has no name and falls back to its MAC.
    assert_eq!(output.status.code(), Some(0));
    let rows = stdout_json(&output)?;
    assert_eq!(
        rows.get(1).and_then(|row| row.get("name")),
        Some(&serde_json::json!("AA:BB:CC:00:00:03"))
    );
    Ok(())
}

/// Set the `IP_DATA` xpath that the `wan` leaf reads.
const WAN_XPATH: &str = "Device/IP/Interfaces/Interface[Alias=\"IP_DATA\"]";

#[test]
fn test_cli_wan() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(WAN_XPATH, Fixture::WanIpData);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-wan")?;

    // Act
    let output = run_leaf(&cache, &url, &["wan"])?;

    // Assert — the typed method sends exactly one IP_DATA read.
    assert_eq!(output.status.code(), Some(0));
    let row = stdout_json(&output)?;
    assert_eq!(
        object_keys(&row),
        vec![
            "ifname",
            "ipv4",
            "ipv6",
            "ipv6_prefixes",
            "link_up_s",
            "stats",
            "status",
        ]
    );
    assert_eq!(row.get("status"), Some(&serde_json::json!("UP")));
    assert_eq!(row.get("ifname"), Some(&serde_json::json!("ppp0")));
    assert_eq!(row.get("link_up_s"), Some(&serde_json::json!(88255)));
    assert_eq!(
        row.pointer("/ipv4/0/IPAddress"),
        Some(&serde_json::json!("<redacted-ipv4>"))
    );
    assert_eq!(
        row.pointer("/stats/BytesSent"),
        Some(&serde_json::json!("21749412855"))
    );
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "getValue"), 1);
    assert_eq!(
        recorded
            .iter()
            .filter(|request| request.method == "getValue")
            .filter(|request| request.xpath.as_deref() == Some(WAN_XPATH))
            .count(),
        1
    );
    Ok(())
}

#[test]
fn test_cli_wan_raw() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(WAN_XPATH, Fixture::WanIpData);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-wan-raw")?;

    // Act
    let output = run_leaf(&cache, &url, &["wan", "--raw"])?;

    // Assert — the raw read is the unwrapped interface object with wire keys.
    assert_eq!(output.status.code(), Some(0));
    let row = stdout_json(&output)?;
    assert_eq!(row.get("Status"), Some(&serde_json::json!("UP")));
    assert_eq!(row.get("IfcName"), Some(&serde_json::json!("ppp0")));
    assert_eq!(row.get("LastChange"), Some(&serde_json::json!(88255)));
    assert!(!object_keys(&row).contains(&"Interface"));
    Ok(())
}

/// Set the expected compact stdout of `fiber` (`cli.py:920-949`).
const FIBER_STDOUT: &str = concat!(
    r#"{"status":"UP","alarm":"NO_ALARM","rx_dbm":-19.8,"tx_dbm":3.2,"temp_c":45.0,"#,
    r#""voltage_v":3.3,"bias_ma":6.5,"vendor":"ACME","part":"PN-1","last_change_s":120,"#,
    r#""onu_state":"OPERATION","onu_mode":"ONU","olt_vendor":"ALCL","onu_serial":"SN123","#,
    r#""images":[{"version":"v1","active":true,"committed":true}]}"#,
    "\n"
);

#[test]
fn test_cli_fiber() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/Optical/Interfaces/Interface[@uid=\"1\"]",
        Fixture::CliFiber,
    );
    modem.set_get_reply_for("Device/Optical/G988", Fixture::CliFiber);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-fiber")?;

    // Act
    let output = run_leaf(&cache, &url, &["fiber"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), FIBER_STDOUT.as_bytes());
    Ok(())
}

#[test]
fn test_cli_fiber_missing_module_is_an_empty_object() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the optical read fails, so the module is absent (`cli.py:920-957`).
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/Optical/Interfaces/Interface[@uid=\"1\"]",
        Fixture::CliFiberMissing,
    );
    modem.set_get_reply_for("Device/Optical/G988", Fixture::CliFiberMissing);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-fiber-missing")?;

    // Act
    let output = run_leaf(&cache, &url, &["fiber"])?;

    // Assert — no all-null object is emitted.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{}\n");
    Ok(())
}

/// Set the expected compact stdout of `lan` (`cli.py:974-997`).
const LAN_STDOUT: &str = concat!(
    r#"{"ipv4":[{"IPAddress":"192.168.1.1","SubnetMask":"255.255.255.0","#,
    r#""AddressingType":"Static"}],"dhcp_server":true,"pool":{"Enable":true,"#,
    r#""Status":"Enabled","IPInterface":"Device/IP/Interfaces/Interface[IP_BR_LAN]","#,
    r#""MinAddress":"192.168.1.10","MaxAddress":"192.168.1.200","#,
    r#""SubnetMask":"255.255.255.0","IPRouters":"192.168.1.1","#,
    r#""DNSServers":"192.168.1.1","DomainName":"lan","LeaseTime":86400}}"#,
    "\n"
);

#[test]
fn test_cli_lan() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/IP/Interfaces/Interface[Alias=\"IP_BR_LAN\"]/IPv4Addresses",
        Fixture::CliLan,
    );
    modem.set_get_reply_for(
        "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]",
        Fixture::CliLan,
    );
    modem.set_get_reply_for("Device/DHCPv4/Server/Enable", Fixture::CliLan);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-lan")?;

    // Act
    let output = run_leaf(&cache, &url, &["lan"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), LAN_STDOUT.as_bytes());
    Ok(())
}

/// Set the expected compact stdout of `dns` (`cli.py:1337-1355`).
const DNS_STDOUT: &str = concat!(
    r#"{"hostnames":"router","local_domains":"lan","servers":[{"Alias":"Cloudflare","#,
    r#""Enable":true,"Status":"Enabled","DNSServer":"1.1.1.1","Type":"Static"}],"#,
    r#""relay":{"Enable":false,"Status":"Disabled","ForwardedQueries":0},"#,
    r#""forwardings":[{"uid":1,"server":"9.9.9.9","enable":true},"#,
    r#"{"uid":2,"server":"","enable":false}]}"#,
    "\n"
);

#[test]
fn test_cli_dns() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/DNS", Fixture::CliDns);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-dns")?;

    // Act
    let output = run_leaf(&cache, &url, &["dns"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), DNS_STDOUT.as_bytes());
    Ok(())
}

/// Set the expected compact stdout of `time` (`cli.py:1443-1449`).
const TIME_STDOUT: &str = concat!(
    r#"{"CurrentLocalTime":"2026-12-07T16:04:58+01:00","TimeZone":"CET","#,
    r#""NTPServer":"pool.ntp.org","Enable":true,"Offset":1}"#,
    "\n"
);

#[test]
fn test_cli_time() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Time", Fixture::CliTime);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-time")?;

    // Act
    let output = run_leaf(&cache, &url, &["time"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), TIME_STDOUT.as_bytes());
    Ok(())
}

/// Set the expected compact stdout of `voice` (`cli.py:1450-1468`).
const VOICE_STDOUT: &str = concat!(
    r#"{"lines":[{"uid":1,"Enable":true,"Status":"Up","DirectoryNumber":"+4155","#,
    r#""CallState":"Idle"},{"uid":2,"Status":"Down"}],"ports":[{"Alias":"FXS1","#,
    r#""PhyInterfaceType":"FXS","Status":"Up","Description":"Phone 1"}]}"#,
    "\n"
);

#[test]
fn test_cli_voice() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Services/VoiceServices", Fixture::CliVoice);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-voice")?;

    // Act
    let output = run_leaf(&cache, &url, &["voice"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), VOICE_STDOUT.as_bytes());
    Ok(())
}

/// Set the expected compact stdout of `usb` (`cli.py:1469-1475`).
const USB_STDOUT: &str = concat!(
    r#"{"Enable":true,"Interfaces":{"Interface":[{"Alias":"USB1","Status":"Up","#,
    r#""Devices":[{"Device":{"VID":"1d6b","PID":"0002"}}]}]}}"#,
    "\n"
);

#[test]
fn test_cli_usb() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/USB", Fixture::CliUsb);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-usb")?;

    // Act
    let output = run_leaf(&cache, &url, &["usb"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), USB_STDOUT.as_bytes());
    Ok(())
}

#[test]
fn test_cli_leds_read_sends_no_write() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Managers/Led/LedPowerSaving", Fixture::CliLeds);
    modem.set_get_reply_for("Device/Managers/Led/LedPowerSavingMode", Fixture::CliLeds);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-leds")?;

    // Act
    let output = run_leaf(&cache, &url, &["leds"])?;

    // Assert — one read request with two actions, and no write action.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout.as_slice(),
        b"{\"power_saving\":false,\"mode\":\"Auto\"}\n"
    );
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "getValue"), 2);
    assert_eq!(count_method(&recorded, "setValue"), 0);
    assert_eq!(count_method(&recorded, "addChild"), 0);
    assert_eq!(count_method(&recorded, "deleteChild"), 0);
    assert_eq!(count_method(&recorded, "reinitialize"), 0);
    assert_eq!(
        recorded
            .iter()
            .find(|request| request.method == "getValue")
            .map(|request| request.action_count),
        Some(2)
    );
    Ok(())
}

// ---------------------------------------------------------------- RE7.P2 group reads

#[test]
fn test_cli_host_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliHostShow);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-host-show")?;

    // Act
    let output = run_leaf(&cache, &url, &["host", "show", "laptop"])?;

    // Assert — the raw host object and no write action.
    assert_eq!(output.status.code(), Some(0));
    let expected = serde_json::json!({
        "uid": 1,
        "UserFriendlyName": "laptop",
        "IPAddress": "192.0.2.10",
        "PhysAddress": "AA:BB:CC:00:00:01",
        "Active": true,
        "InterfaceType": "Ethernet",
        "AddressSource": "DHCP",
        "UserDeviceType": "COMPUTER",
        "LeaseTimeRemaining": 3600,
        "AssociatedDevice": "Device/Hosts/Hosts/Host[AA:BB:CC:00:00:01]",
    });
    let row = stdout_json(&output)?;
    assert_eq!(row, expected);
    assert_eq!(row.get("HostName"), None);
    assert_eq!(output.stderr.as_slice(), b"");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_writes(&recorded), 0);
    let read = recorded
        .iter()
        .find(|request| request.method == "getValue")
        .ok_or("one getValue request")?;
    assert_eq!(
        read.request.pointer("/request/actions/0/options"),
        Some(&serde_json::json!({"capability-flags": {"interface": true}}))
    );
    Ok(())
}

#[test]
fn test_cli_host_show_miss_exits_seven() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliHostShow);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-host-show-miss")?;

    // Act
    let output = run_leaf(&cache, &url, &["host", "show", "nobody"])?;

    // Assert
    assert_eq!(output.status.code(), Some(7));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_eq!(
        output.stderr.as_slice(),
        b"{\"error\":{\"type\":\"not_found\",\"message\":\"no host matching 'nobody'\"}}\n"
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_wifi_list() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/WiFi/SSIDs", Fixture::CliWifiList);
    modem.set_get_reply_for("Device/WiFi/AccessPoints", Fixture::CliWifiList);
    modem.set_get_reply_for("Device/WiFi/Radios", Fixture::CliWifiList);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-wifi-list")?;

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "list"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([
            {
                "alias": "WL_PRIV_5G",
                "ap": "PRIV1",
                "radio": "RADIO5G",
                "band": "5GHz",
                "ssid": "home-5g",
                "enabled": true,
                "status": "UP",
                "hidden": true,
                "security": "WPA2_PERSONAL",
                "password": "",
                "channel": 36,
                "bandwidth": "80MHz",
                "clients": 2,
                "bssid": "AA:BB:CC:DD:EE:01",
            },
            {
                "alias": "WL_GUEST",
                "ap": "GUEST1",
                "ssid": "guest",
                "enabled": false,
                "status": "Down",
                "hidden": false,
                "security": "NONE",
                "password": "",
                "clients": 0,
                "bssid": null,
            },
        ])
    );
    assert_eq!(output.stderr.as_slice(), b"");
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_wifi_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/WiFi/SSIDs", Fixture::CliWifiShow);
    modem.set_get_reply_for("Device/WiFi/AccessPoints", Fixture::CliWifiShow);
    modem.set_get_reply_for("Device/WiFi/Radios", Fixture::CliWifiShow);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-wifi-show")?;

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "show", "PRIV1"])?;

    // Assert — the stored passphrase is redacted by default.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "alias": "WL_PRIV_5G",
            "ap": "PRIV1",
            "radio": "RADIO5G",
            "band": "5GHz",
            "ssid": "home-5g",
            "enabled": true,
            "status": "UP",
            "hidden": true,
            "security": "WPA2_PERSONAL",
            "password": "***",
            "channel": 36,
            "bandwidth": "80MHz",
            "clients": 2,
            "bssid": "AA:BB:CC:DD:EE:01",
        })
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_wifi_show_with_show_secrets_returns_the_passphrase()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/WiFi/SSIDs", Fixture::CliWifiShow);
    modem.set_get_reply_for("Device/WiFi/AccessPoints", Fixture::CliWifiShow);
    modem.set_get_reply_for("Device/WiFi/Radios", Fixture::CliWifiShow);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-wifi-show-secrets")?;

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "show", "PRIV1", "--show-secrets"])?;

    // Assert — `--show-secrets` returns the real value (`test_cli.py:100-115`).
    assert_eq!(output.status.code(), Some(0));
    let row = stdout_json(&output)?;
    assert_eq!(row.get("password"), Some(&serde_json::json!("hunter22")));
    Ok(())
}

#[test]
fn test_cli_wifi_radios() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/WiFi/Radios", Fixture::CliWifiRadios);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-wifi-radios")?;

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "radios"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([
            {
                "Alias": "RADIO5G",
                "Enable": true,
                "Status": "Up",
                "OperatingFrequencyBand": "5GHz",
                "OperatingStandards": "a,ac,ax",
                "Channel": 36,
                "AutoChannelEnable": false,
                "OperatingChannelBandwidth": "80MHz",
                "CurrentOperatingChannelBandwidth": "80MHz",
                "ChannelsInUse": "36",
                "PossibleChannels": "36,40,44,48",
                "TransmitPower": 100,
                "MaxBitRate": 1200,
                "RegulatoryDomain": "CH",
            },
            {
                "Alias": "RADIO2G4",
                "Enable": true,
                "Status": "Up",
                "OperatingFrequencyBand": "2.4GHz",
                "OperatingStandards": "b,g,n",
                "Channel": 6,
                "AutoChannelEnable": true,
                "OperatingChannelBandwidth": "20MHz",
                "PossibleChannels": "1-13",
                "TransmitPower": 100,
            },
        ])
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_wifi_clients() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/WiFi/AccessPoints", Fixture::CliWifiClients);
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliWifiClients);
    modem.set_get_reply_for("Device/WiFi/SSIDs", Fixture::CliWifiClients);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-wifi-clients")?;

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "clients"])?;

    // Assert — the default keeps the active association only.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([{
            "name": "laptop",
            "mac": "aa:bb:cc:00:00:01",
            "ip": "192.0.2.10",
            "ap": "PRIV1",
            "ssid": "home-5g",
            "signal_dbm": -55,
            "down_kbps": 866_000,
            "up_kbps": 433_000,
            "std": "802.11ax",
            "active": true,
        }])
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_wifi_clients_all_includes_inactive() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/WiFi/AccessPoints", Fixture::CliWifiClients);
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliWifiClients);
    modem.set_get_reply_for("Device/WiFi/SSIDs", Fixture::CliWifiClients);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-wifi-clients-all")?;

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "clients", "-a"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([
            {
                "name": "laptop",
                "mac": "aa:bb:cc:00:00:01",
                "ip": "192.0.2.10",
                "ap": "PRIV1",
                "ssid": "home-5g",
                "signal_dbm": -55,
                "down_kbps": 866_000,
                "up_kbps": 433_000,
                "std": "802.11ax",
                "active": true,
            },
            {
                "name": "printer",
                "mac": "aa:bb:cc:00:00:02",
                "ip": "192.0.2.11",
                "ap": "PRIV1",
                "ssid": "home-5g",
                "signal_dbm": -70,
                "down_kbps": null,
                "up_kbps": null,
                "std": null,
                "active": false,
            },
        ])
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_wifi_neighbors() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/WiFi/NeighboringWiFiDiagnostic",
        Fixture::CliWifiNeighbors,
    );
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-wifi-neighbors")?;

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "neighbors"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "Result": [{"SSID": "neighbor", "SignalStrength": -70, "Channel": 11}]
        })
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_dhcp_leases() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/Clients",
        Fixture::CliDhcpLeases,
    );
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliDhcpLeases);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-dhcp-leases")?;

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "leases"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([{
            "name": "laptop",
            "ip": "192.0.2.10",
            "mac": "aa:bb:cc:00:00:01",
            "lease_s": 3600,
            "active": true,
        }])
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_dhcp_leases_all_includes_inactive() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/Clients",
        Fixture::CliDhcpLeases,
    );
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliDhcpLeases);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-dhcp-leases-all")?;

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "leases", "-a"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([
            {
                "name": "laptop",
                "ip": "192.0.2.10",
                "mac": "aa:bb:cc:00:00:01",
                "lease_s": 3600,
                "active": true,
            },
            {
                "name": "printer",
                "ip": "192.0.2.11",
                "mac": "aa:bb:cc:00:00:02",
                "lease_s": 0,
                "active": false,
            },
        ])
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_dhcp_reservations() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/StaticAddresses",
        Fixture::CliDhcpReservations,
    );
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-dhcp-reservations")?;

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "reservations"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([
            {"alias": "RES_1", "mac": "AA:BB:CC:00:00:01", "ip": "192.0.2.50", "enabled": true},
            {"alias": "RES_2", "mac": "AA:BB:CC:00:00:02", "ip": "192.0.2.51", "enabled": false},
        ])
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_portfw_list() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/NAT/PortMappings", Fixture::CliPortfwList);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-portfw-list")?;

    // Act
    let output = run_leaf(&cache, &url, &["portfw", "list"])?;

    // Assert — DMZ, UPnP and hidden mappings are filtered by default.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([{
            "uid": 1,
            "alias": "PORTFW_RULE_1",
            "desc": "web",
            "enabled": true,
            "status": "Enabled",
            "proto": "TCP",
            "ext_port": "443",
            "int_port": 8443,
            "ip": "192.0.2.10",
            "remote": null,
            "service": "web",
            "creator": "WebUI",
        }])
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_portfw_list_all_keeps_every_mapping() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/NAT/PortMappings", Fixture::CliPortfwList);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-portfw-list-all")?;

    // Act
    let output = run_leaf(&cache, &url, &["portfw", "list", "-a"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let rows = stdout_json(&output)?;
    assert_eq!(rows.as_array().map(Vec::len), Some(4));
    assert_eq!(
        rows.get(2),
        Some(&serde_json::json!({
            "uid": 3,
            "alias": "UPNP_1",
            "desc": null,
            "enabled": true,
            "status": null,
            "proto": null,
            "ext_port": "5000-5010",
            "int_port": 5000,
            "ip": "192.0.2.30",
            "remote": "198.51.100.9",
            "service": "x",
            "creator": "UPNP",
        }))
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_dmz_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/NAT/PortMappings/PortMapping[Service=\"DMZ\"]",
        Fixture::CliDmzShow,
    );
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-dmz-show")?;

    // Act
    let output = run_leaf(&cache, &url, &["dmz", "show"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "enabled": true,
            "status": "Enabled",
            "ip": "192.0.2.20",
            "mac": "AA:BB:CC:00:00:20",
        })
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_firewall_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Firewall", Fixture::CliFirewallShow);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-firewall-show")?;

    // Act
    let output = run_leaf(&cache, &url, &["firewall", "show"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "Enable": true,
            "Config": "MEDIUM",
            "AdvancedLevel": "LOW",
            "Type": "IPv4",
            "PortScanDetection": true,
            "BlockFragmentedIPPackets": false,
            "levels": ["LOW", "MEDIUM"],
            "interfaces": [{
                "uid": 1,
                "iface": "IP_DATA",
                "RespondToPing4": false,
                "RespondToPing6": true,
                "EnableIpSourceCheck": true,
            }],
        })
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_ddns_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Services/DynamicDNS", Fixture::CliDdnsShow);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-ddns-show")?;

    // Act
    let output = run_leaf(&cache, &url, &["ddns", "show"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "clients": [{
                "uid": 1,
                "Enable": true,
                "Username": "user",
                "Password": "",
                "LastUpdateStatus": "OK",
                "hostnames": ["home.example", "x.example"],
            }],
            "services": ["dyndns", "noip"],
        })
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_upnp_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/UPnP/Device", Fixture::CliUpnpShow);
    modem.set_get_reply_for("Device/NAT/PortMappings", Fixture::CliUpnpShow);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-upnp-show")?;

    // Act
    let output = run_leaf(&cache, &url, &["upnp", "show"])?;

    // Assert — only the `Creator="UPNP"` mapping is kept.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "enabled": true,
            "igd": true,
            "mappings": [{
                "uid": 10,
                "alias": "UPNP_1",
                "desc": null,
                "enabled": null,
                "status": null,
                "proto": null,
                "ext_port": "5000-5010",
                "int_port": 5000,
                "ip": "192.0.2.30",
                "remote": null,
                "service": "x",
                "creator": "UPNP",
            }],
        })
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_diag_arp() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/ARP/ArpTables", Fixture::CliDiagArp);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-diag-arp")?;

    // Act
    let output = run_leaf(&cache, &url, &["diag", "arp"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([{
            "Alias": "Br0",
            "IPAddress": "192.0.2.10",
            "PhysAddress": "AA:BB:CC:00:00:01",
            "Status": "Reachable",
            "Interface": "Device/IP/Interfaces/Interface[Alias=\"IP_BR_LAN\"]",
        }])
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_diag_speedtest_results() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/IP/Diagnostics/SpeedTest",
        Fixture::CliDiagSpeedtestResults,
    );
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-diag-speedtest-results")?;

    // Act
    let output = run_leaf(&cache, &url, &["diag", "speedtest-results"])?;

    // Assert — the raw `SpeedTest` object, with the leaf wrapper stripped
    // (`cli.py:1604-1608`).
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "Enable": true,
            "Status": "Complete",
            "DiagnosticsState": "Complete",
            "Download": 10.5,
            "Upload": 1.5,
            "Latency": 10,
            "SelectedServerAddress": "speedtest.example:8080",
            "SelectedServerName": "speedtest.example",
            "History": {
                "Timestamp": "1700000000,1700000100",
                "SelectedServerAddress": "a,b",
                "BlockTraffic": "false,true",
                "Latency": "10,20",
                "Upload": "1.5,2.5",
                "Download": "10.5,20.5",
            },
        })
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

/// Set the log text that the `cli_system_logs` fixture serves.
const SYSTEM_LOGS_TEXT: &str = "2026-12-07 10:00:00 INFO boot\n2026-12-07 10:00:01 INFO ready\n";

#[test]
fn test_cli_system_logs() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-system-logs")?;

    // Act
    let output = run_leaf(&cache, &url, &["system", "logs"])?;

    // Assert — the raw text, not JSON, with its trailing newline.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), SYSTEM_LOGS_TEXT.as_bytes());
    assert_eq!(output.stderr.as_slice(), b"");
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_system_logs_tail() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-system-logs-tail")?;

    // Act
    let output = run_leaf(&cache, &url, &["system", "logs", "--tail", "1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout.as_slice(),
        b"2026-12-07 10:00:01 INFO ready\n"
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_system_logs_save() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-system-logs-save")?;
    let path =
        std::env::temp_dir().join(format!("sagemcom-cli-logs-{}-save.log", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let path_text = path.to_string_lossy().into_owned();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["system", "logs", "--save", path_text.as_str()],
    )?;

    // Assert — the file is created 0600 with the redacted text.
    assert_eq!(output.status.code(), Some(0));
    let row = stdout_json(&output)?;
    assert_eq!(row.get("ok"), Some(&serde_json::json!(true)));
    assert_eq!(row.get("path"), Some(&serde_json::json!(path_text)));
    assert_eq!(
        row.get("bytes"),
        Some(&serde_json::json!(SYSTEM_LOGS_TEXT.chars().count()))
    );
    assert_eq!(std::fs::read_to_string(&path)?, SYSTEM_LOGS_TEXT);
    assert_eq!(
        std::fs::metadata(&path)?.permissions().mode() & 0o777,
        0o600
    );
    let _ = std::fs::remove_file(&path);
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

#[test]
fn test_cli_system_logs_save_unwritable_path_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the parent directory does not exist, so the write must fail
    // with the typed usage error, not a panic and not a false success.
    let (_runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-system-logs-unwritable")?;
    let path = std::env::temp_dir().join(format!(
        "sagemcom-cli-missing-{}-dir/logs.log",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let path_text = path.to_string_lossy().into_owned();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["system", "logs", "--save", path_text.as_str()],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("usage")
    );
    let message = envelope
        .pointer("/error/message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    assert!(message.starts_with("cannot write "));
    Ok(())
}

#[test]
fn test_cli_system_accounts() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/UserAccounts", Fixture::CliSystemAccounts);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-system-accounts")?;

    // Act
    let output = run_leaf(&cache, &url, &["system", "accounts"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([
            {"name": "admin", "write": ["WAN"], "read_only": ["LAN"]},
            {"name": "guest", "write": [], "read_only": ["LAN"]},
        ])
    );
    assert_eq!(count_writes(&runtime.block_on(modem.recording())), 0);
    Ok(())
}

// ------------------------------------------------- raw reads and discovery

#[test]
fn test_cli_get_single_xpath() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — one xpath prints its value (`cli.py:319-333`).
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliGetSingle);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-get-single")?;

    // Act
    let output = run_leaf(&cache, &url, &["get", "Device/DeviceInfo/UpTime"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"100\n");
    assert_eq!(output.stderr.as_slice(), b"");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "getValue"), 1);
    assert_eq!(count_writes(&recorded), 0);
    Ok(())
}

#[test]
fn test_cli_get_multi_xpaths() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — several xpaths share one request and print `{xpath: value}`.
    let (runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliGetMulti);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-get-multi")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "get",
            "Device/DeviceInfo/SerialNumber",
            "Device/DeviceInfo/UpTime",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "Device/DeviceInfo/SerialNumber": "SER-1",
            "Device/DeviceInfo/UpTime": 100
        })
    );
    assert_eq!(output.stderr.as_slice(), b"");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "getValue"), 2);
    Ok(())
}

#[test]
fn test_cli_get_predicate_returns_a_list() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a predicate that matches several nodes yields a list.
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliGetPredicate);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-get-predicate")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["get", "Device/Hosts/Hosts/Host[Active=\"true\"]/HostName"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"[\"laptop\",\"phone\"]\n");
    Ok(())
}

#[test]
fn test_cli_get_multi_error_becomes_an_error_object() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a failed action in the multi form keeps its position.
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliGetMultiError);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-get-multi-error")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["get", "Device/DeviceInfo/MACAddress", "Device/NoSuchLeaf"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "Device/DeviceInfo/MACAddress": "AA:BB:CC:DD:EE:FF",
            "Device/NoSuchLeaf": {"error": "XMO_UNKNOWN_PATH_ERR"}
        })
    );
    Ok(())
}

#[test]
fn test_cli_get_single_router_error_exits_four() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a single xpath raises its router error (`cli.py:325`).
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::XpathUnknownPathError);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-get-single-error")?;

    // Act
    let output = run_leaf(&cache, &url, &["get", "Device/NoSuchLeaf"])?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("router")
    );
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("XMO_UNKNOWN_PATH_ERR")
    );
    Ok(())
}

#[test]
fn test_cli_tree_default_depth() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the defaults are `Device` and depth 1 (`cli.py:336-338`).
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliTree);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-tree-default")?;

    // Act
    let output = run_leaf(&cache, &url, &["tree"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "DeviceInfo": "{2 keys}",
            "Hosts": "[1 items]"
        })
    );
    Ok(())
}

#[test]
fn test_cli_tree_deeper_depth_expands_one_more_level() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliTree);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-tree-deeper")?;

    // Act
    let output = run_leaf(&cache, &url, &["tree", "Device", "-d", "2"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "DeviceInfo": {"SerialNumber": "SER-DEEP", "UpTime": 100},
            "Hosts": {
                "_len": 1,
                "_ids": ["laptop"],
                "_item": "{4 keys}"
            }
        })
    );
    Ok(())
}

#[test]
fn test_cli_tree_never_dumps_values_below_the_cut() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliTree);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-tree-no-values")?;

    // Act
    let output = run_leaf(&cache, &url, &["tree"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert!(!stdout.contains("SER-DEEP"));
    assert!(!stdout.contains("192.0.2.10"));
    assert!(!stdout.contains("laptop"));
    assert!(stdout.contains("{2 keys}"));
    assert!(stdout.contains("[1 items]"));
    Ok(())
}

#[test]
fn test_cli_describe_single() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliDescribe);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-describe-single")?;

    // Act
    let output = run_leaf(&cache, &url, &["describe", "Device/Firewall/Config"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "xpath": "Device/Firewall/Config",
            "value": "LOW",
            "type": "int32",
            "writable": true,
            "kind": "config",
            "enum": ["LOW", "HIGH"],
            "min-value": 0,
            "max-value": 4,
            "min-length": 1,
            "max-length": 8,
            "pattern": "^[A-Z]+$",
            "default": "LOW"
        })
    );
    Ok(())
}

#[test]
fn test_cli_describe_container_is_node_and_multi_is_a_list()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — several xpaths print a list, and a container reads `<node>`.
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliDescribeMulti);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-describe-multi")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["describe", "Device/Firewall", "Device/NoSuchLeaf"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([
            {
                "xpath": "Device/Firewall",
                "value": "<node>",
                "type": "boolean",
                "writable": true,
                "kind": "config"
            },
            {"xpath": "Device/NoSuchLeaf", "error": "XMO_UNKNOWN_PATH_ERR"}
        ])
    );
    Ok(())
}

#[test]
fn test_cli_commands_lists_every_group() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `commands` never connects (`cli.py:272-293`).
    let cache = TempCacheRoot::new("cli-commands")?;

    // Act
    let output = run_cli(&cache, &["commands"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout)?;
    let cmds: Vec<&str> = rows
        .iter()
        .filter_map(|row| row.get("cmd").and_then(serde_json::Value::as_str))
        .collect();
    let missing_groups: Vec<&str> = GROUP_NAMES
        .iter()
        .copied()
        .filter(|group| !cmds.iter().any(|cmd| cmd.starts_with(&format!("{group} "))))
        .collect();
    let re7_leaves = ["get", "tree", "describe", "commands", "paths"];
    let missing_leaves: Vec<&str> = re7_leaves
        .iter()
        .copied()
        .filter(|leaf| !cmds.contains(leaf))
        .collect();
    assert_eq!(missing_groups, Vec::<&str>::new());
    assert_eq!(missing_leaves, Vec::<&str>::new());
    assert_eq!(
        rows.iter()
            .filter(|row| row.get("args").is_none() || row.get("opts").is_none())
            .count(),
        0
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row
                .get("help")
                .and_then(serde_json::Value::as_str)
                .is_none_or(str::is_empty))
            .count(),
        0
    );
    Ok(())
}

#[test]
fn test_cli_paths_catalog_unavailable_exit_four() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the catalog asset is a named exclusion (`PARITY.md` §7.2).
    let cache = TempCacheRoot::new("cli-paths")?;

    // Act
    let output = run_cli(&cache, &["paths", "__no_such_term__"])?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("router")
    );
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("catalog unavailable")
    );
    Ok(())
}

#[test]
fn test_cli_tree_router_error_exits_four() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `tree` reads one xpath and raises the router error.
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::XpathUnknownPathError);
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-tree-error")?;

    // Act
    let output = run_leaf(&cache, &url, &["tree", "Device/NoSuchLeaf"])?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("router")
    );
    Ok(())
}

// ---------------------------------------------------------------- RE8.P1 writes

/// Hold the `set --dry-run` shape fixture.
const SET_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_set_dry_run.json"
));

/// Hold the `rpc reboot --dry-run` shape fixture.
const RPC_REBOOT_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_rpc_reboot_dry_run.json"
));

/// Hold the `batch --dry-run` shape fixture.
const BATCH_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_batch_dry_run.json"
));

/// Return the `payload` member of one shape fixture.
fn fixture_payload(text: &str) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    value
        .get("payload")
        .cloned()
        .ok_or_else(|| "the fixture has no payload".into())
}

/// Assert that one run sent no HTTP request at all.
fn assert_no_requests(runtime: &tokio::runtime::Runtime, modem: &FakeModem) {
    assert_eq!(runtime.block_on(modem.recording()).len(), 0);
}

/// Return the one recorded request that carries a method.
fn one_request<'a>(
    recorded: &'a [support::RecordedRequest],
    method: &str,
) -> Result<&'a support::RecordedRequest, Box<dyn std::error::Error>> {
    recorded
        .iter()
        .find(|request| request.method == method)
        .ok_or_else(|| format!("no {method} request").into())
}

/// Write one batch file into the test cache root.
fn batch_file(
    cache: &TempCacheRoot,
    label: &str,
    text: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = cache.path().join(label);
    std::fs::write(&path, text)?;
    Ok(path)
}

/// Return one path as a command-line argument.
fn path_arg(path: &Path) -> Result<&str, Box<dyn std::error::Error>> {
    path.to_str().ok_or_else(|| "the path is not UTF-8".into())
}

/// Hold one batch with two non-destructive actions.
const BATCH_MIXED: &str = r#"[
  {"method":"setValue","xpath":"Device/DeviceInfo/SerialNumber","parameters":{"value":"X"}},
  {"method":"addChild","xpath":"Device/NAT/PortMappings","parameters":{"value":{"PortMapping":{}}}}
]"#;

/// Hold one batch with a destructive action.
const BATCH_DESTRUCTIVE: &str = r#"[
  {"method":"setValue","xpath":"Device/DeviceInfo/SerialNumber","parameters":{"value":"X"}},
  {"method":"deleteChild","xpath":"Device/NAT/PortMappings/PortMapping"}
]"#;

#[test]
fn test_cli_set_str_emits_a_string_set_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-set-str")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["set", "Device/Firewall/Config", "5", "-t", "str"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "setValue"), 1);
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(write.action_count, 1);
    assert_eq!(
        write.request.pointer("/request/actions/0/parameters/value"),
        Some(&serde_json::json!("5"))
    );
    Ok(())
}

#[test]
fn test_cli_set_int_emits_a_number_set_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-set-int")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["set", "Device/Firewall/Config", "5", "-t", "int"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        one_request(&recorded, "setValue")?
            .request
            .pointer("/request/actions/0/parameters/value"),
        Some(&serde_json::json!(5))
    );
    Ok(())
}

#[test]
fn test_cli_set_bool_emits_a_boolean_set_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-set-bool")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["set", "Device/Firewall/Enable", "off", "-t", "bool"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        one_request(&recorded, "setValue")?
            .request
            .pointer("/request/actions/0/parameters/value"),
        Some(&serde_json::json!(false))
    );
    Ok(())
}

#[test]
fn test_cli_set_json_emits_an_object_set_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-set-json")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "set",
            "Device/Firewall/Config",
            r#"{"Level":"HIGH"}"#,
            "-t",
            "json",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        one_request(&recorded, "setValue")?
            .request
            .pointer("/request/actions/0/parameters/value"),
        Some(&serde_json::json!({"Level": "HIGH"}))
    );
    Ok(())
}

#[test]
fn test_cli_set_auto_emits_a_json_literal() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-set-auto-literal")?;

    // Act
    let output = run_leaf(&cache, &url, &["set", "Device/Firewall/Enable", "true"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        one_request(&recorded, "setValue")?
            .request
            .pointer("/request/actions/0/parameters/value"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[test]
fn test_cli_set_auto_keeps_plain_text() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-set-auto-text")?;

    // Act
    let output = run_leaf(&cache, &url, &["set", "Device/Firewall/Config", "HIGH"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        one_request(&recorded, "setValue")?
            .request
            .pointer("/request/actions/0/parameters/value"),
        Some(&serde_json::json!("HIGH"))
    );
    Ok(())
}

#[test]
fn test_cli_set_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-set-dry-run")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["set", "Device/Firewall/Config", "HIGH", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(SET_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_set_invalid_bool_exits_two_and_sends_nothing() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-set-bad-bool")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["set", "Device/Firewall/Enable", "maybe", "-t", "bool"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("not a boolean: maybe")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_add_emits_an_add_child_action() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-add")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "add",
            "Device/NAT/PortMappings",
            r#"{"PortMapping":{"Description":"x"}}"#,
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "addChild"), 1);
    let write = one_request(&recorded, "addChild")?;
    assert_eq!(write.action_count, 1);
    assert_eq!(
        write.request.pointer("/request/actions/0/parameters/value"),
        Some(&serde_json::json!({"PortMapping": {"Description": "x"}}))
    );
    assert_eq!(
        write.request.pointer("/request/actions/0/parameters/uid"),
        None
    );
    Ok(())
}

#[test]
fn test_cli_add_with_uid_adds_the_uid_parameter() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-add-uid")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "add",
            "Device/NAT/PortMappings",
            r#"{"PortMapping":{"Description":"x"}}"#,
            "--uid",
            "3",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        one_request(&recorded, "addChild")?
            .request
            .pointer("/request/actions/0/parameters/uid"),
        Some(&serde_json::json!(3))
    );
    Ok(())
}

#[test]
fn test_cli_add_invalid_json_exits_two_and_sends_nothing() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-add-bad-json")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["add", "Device/NAT/PortMappings", "not-json"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_delete_without_yes_exits_six_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-delete-confirm")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["delete", "Device/NAT/PortMappings/PortMapping[@uid=\"3\"]"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(6));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope,
        serde_json::json!({
            "error": {
                "type": "confirmation_required",
                "message": "delete is destructive; re-run with --yes (or --dry-run to preview)",
                "actions": [{
                    "method": "deleteChild",
                    "xpath": "Device/NAT/PortMappings/PortMapping[@uid=\"3\"]",
                }],
            }
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_delete_with_yes_sends_exactly_one_action() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-delete-yes")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "delete",
            "Device/NAT/PortMappings/PortMapping[@uid=\"3\"]",
            "--yes",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_writes(&recorded), 1);
    let write = one_request(&recorded, "deleteChild")?;
    assert_eq!(write.action_count, 1);
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/NAT/PortMappings/PortMapping[@uid=\"3\"]")
    );
    Ok(())
}

#[test]
fn test_cli_delete_dry_run_sends_nothing() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-delete-dry-run")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "delete",
            "Device/NAT/PortMappings/PortMapping[@uid=\"3\"]",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(DELETE_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_rpc_key_value_parameters() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-kv")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["rpc", "Device", "nslookup", "Host=example.com", "Port=53"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "nslookup"), 1);
    assert_eq!(
        one_request(&recorded, "nslookup")?
            .request
            .pointer("/request/actions/0/parameters"),
        Some(&serde_json::json!({"Host": "example.com", "Port": 53}))
    );
    Ok(())
}

#[test]
fn test_cli_rpc_json_parameters() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-json")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "rpc",
            "Device",
            "nslookup",
            "--json",
            r#"{"Host":"example.com","Count":2}"#,
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        one_request(&recorded, "nslookup")?
            .request
            .pointer("/request/actions/0/parameters"),
        Some(&serde_json::json!({"Host": "example.com", "Count": 2}))
    );
    Ok(())
}

#[test]
fn test_cli_rpc_invalid_pair_exits_two_and_sends_nothing() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-bad-pair")?;

    // Act
    let output = run_leaf(&cache, &url, &["rpc", "Device", "nslookup", "Host"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_rpc_reboot_without_yes_exits_six_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-reboot-confirm")?;

    // Act
    let output = run_leaf(&cache, &url, &["rpc", "Device", "reboot"])?;

    // Assert
    assert_eq!(output.status.code(), Some(6));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope,
        serde_json::json!({
            "error": {
                "type": "confirmation_required",
                "message": "reboot is destructive; re-run with --yes (or --dry-run to preview)",
                "actions": [{
                    "method": "reboot",
                    "xpath": "Device",
                    "parameters": {"source": "GUI"},
                }],
            }
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_rpc_delete_child_without_yes_sends_one_action() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange — `deleteChild` is not destructive for `rpc`, so the oracle
    // never confirms it (`cli.py:433`).
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-delete-child")?;

    // Act
    let output = run_leaf(&cache, &url, &["rpc", "Device", "deleteChild"])?;

    // Assert — one action is sent, with no refusal.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "deleteChild"), 1);
    let write = one_request(&recorded, "deleteChild")?;
    assert_eq!(write.action_count, 1);
    assert_eq!(write.xpath.as_deref(), Some("Device"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({}))
    );
    Ok(())
}

#[test]
fn test_cli_rpc_delete_child_with_yes_sends_one_action() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `--yes` stays accepted for the leaf, but it is not required.
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-delete-child-yes")?;

    // Act
    let output = run_leaf(&cache, &url, &["rpc", "Device", "deleteChild", "--yes"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "deleteChild"), 1);
    Ok(())
}

#[test]
fn test_cli_rpc_reboot_dry_run_sends_nothing() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-reboot-dry-run")?;

    // Act
    let output = run_leaf(&cache, &url, &["rpc", "Device", "reboot", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(RPC_REBOOT_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_batch_reports_per_action_outcomes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the second action is overridden to fail.
    let (runtime, mut modem) = start_modem()?;
    modem.set_write_reply_for(
        "addChild",
        "Device/NAT/PortMappings",
        Fixture::XpathUnknownPathError,
    );
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-batch-mixed")?;
    let path = batch_file(&cache, "batch.json", BATCH_MIXED)?;

    // Act
    let output = run_leaf(&cache, &url, &["batch", path_arg(&path)?])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!([
            {
                "method": "setValue",
                "xpath": "Device/DeviceInfo/SerialNumber",
                "ok": true,
                "parameters": {},
            },
            {
                "method": "addChild",
                "xpath": "Device/NAT/PortMappings",
                "ok": false,
                "error": {"code": 16_777_221, "description": "XMO_UNKNOWN_PATH_ERR"},
            },
        ])
    );
    let recorded = runtime.block_on(modem.recording());
    let batch = recorded
        .iter()
        .find(|request| request.action_count == 2)
        .ok_or("one two-action request")?;
    assert_eq!(batch.methods, ["setValue", "addChild"]);
    Ok(())
}

#[test]
fn test_cli_batch_destructive_without_yes_exits_six_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-batch-confirm")?;
    let path = batch_file(&cache, "batch.json", BATCH_DESTRUCTIVE)?;

    // Act
    let output = run_leaf(&cache, &url, &["batch", path_arg(&path)?])?;

    // Assert
    assert_eq!(output.status.code(), Some(6));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope,
        serde_json::json!({
            "error": {
                "type": "confirmation_required",
                "message": "batch contains destructive actions; re-run with --yes",
            }
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_batch_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-batch-dry-run")?;
    let path = batch_file(&cache, "batch.json", BATCH_DRY_RUN_ACTIONS)?;

    // Act
    let output = run_leaf(&cache, &url, &["batch", path_arg(&path)?, "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(BATCH_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

/// Hold the action array that the batch dry-run fixture previews.
const BATCH_DRY_RUN_ACTIONS: &str = r#"[
  {"method":"setValue","xpath":"Device/DeviceInfo/SerialNumber","parameters":{"value":"X"}},
  {"method":"deleteChild","xpath":"Device/NAT/PortMappings/PortMapping"}
]"#;

#[test]
fn test_cli_batch_non_array_exits_two_and_sends_nothing() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-batch-non-array")?;
    let path = batch_file(&cache, "batch.json", r#"{"method":"setValue"}"#)?;

    // Act
    let output = run_leaf(&cache, &url, &["batch", path_arg(&path)?])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stderr)?
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("batch input must be a JSON array of actions")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_batch_missing_file_exits_two_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-batch-missing")?;
    let path = cache.path().join("missing.json");

    // Act
    let output = run_leaf(&cache, &url, &["batch", path_arg(&path)?])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_set_request_error_exits_four() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a cached session skips the login, so the write request fails.
    let (_runtime, mut modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-set-request-error")?;
    let login = run_login(&cache, &url)?;
    assert_eq!(login.status.code(), Some(0));
    modem.set_mode(support::Mode::Status500);

    // Act
    let output = run_leaf(&cache, &url, &["set", "Device/Firewall/Config", "HIGH"])?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("router")
    );
    Ok(())
}

#[test]
fn test_cli_rpc_invalid_json_exits_two_and_sends_nothing() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-bad-json")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["rpc", "Device", "nslookup", "--json", "{bad"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_rpc_reinitialize_without_yes_exits_six_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-reinitialize-confirm")?;

    // Act
    let output = run_leaf(&cache, &url, &["rpc", "Device", "reinitialize"])?;

    // Assert
    assert_eq!(output.status.code(), Some(6));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("reinitialize is destructive; re-run with --yes (or --dry-run to preview)")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_rpc_empty_json_falls_back_to_key_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the oracle treats an empty `--json` as absent (`cli.py:432`).
    let (runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("cli-rpc-empty-json")?;

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "rpc",
            "Device",
            "nslookup",
            "--json",
            "",
            "Host=example.com",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        one_request(&recorded, "nslookup")?
            .request
            .pointer("/request/actions/0/parameters"),
        Some(&serde_json::json!({"Host": "example.com"}))
    );
    Ok(())
}

// ---------------------------------------------------------------- RE8.P2 group writes

/// Hold the `host rename --dry-run` shape fixture.
const HOST_RENAME_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_host_rename_dry_run.json"
));

/// Hold the `wifi set --dry-run` shape fixture.
const WIFI_SET_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_wifi_set_dry_run.json"
));

/// Hold the `wifi radio-set --dry-run` shape fixture.
const WIFI_RADIO_SET_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_wifi_radio_set_dry_run.json"
));

/// Hold the `wifi scan --dry-run` shape fixture.
const WIFI_SCAN_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_wifi_scan_dry_run.json"
));

/// Hold the `portfw add --dry-run` shape fixture.
const PORTFW_ADD_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_portfw_add_dry_run.json"
));

/// Hold the `firewall ping --dry-run` shape fixture.
const FIREWALL_PING_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_firewall_ping_dry_run.json"
));

/// Hold the `diag ping --dry-run` shape fixture.
const DIAG_PING_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_diag_ping_dry_run.json"
));

/// Hold the `upnp on --dry-run` shape fixture.
const UPNP_ON_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_upnp_on_dry_run.json"
));

/// Hold the `dhcp set --dry-run` shape fixture.
const DHCP_SET_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_dhcp_set_dry_run.json"
));

/// Hold the `ddns set --dry-run` shape fixture.
const DDNS_SET_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_ddns_set_dry_run.json"
));

/// Set the host table xpath that resolution reads (`cli.py:602`).
const HOSTS_READ_XPATH: &str = "Device/Hosts/Hosts";

/// Set the static-address list xpath that `dhcp unreserve` reads
/// (`cli.py:1031`).
const STATIC_ADDRESSES_XPATH: &str =
    "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/StaticAddresses";

/// Set the port-mapping list xpath (`cli.py:1115`).
const PORT_MAPPINGS_XPATH: &str = "Device/NAT/PortMappings";

/// Set the firewall interface list xpath (`cli.py:1327`).
const FIREWALL_INTERFACES_XPATH: &str = "Device/Firewall/Interfaces";

/// Set the diagnostics interface uid xpath (`cli.py:1500`).
const DIAG_IFACE_UID_XPATH: &str = "Device/IP/Interfaces/Interface[Alias=\"IP_DATA\"]/@uid";

/// Set the band-steering container xpath.
const BAND_STEERING_XPATH: &str = "Device/WiFi/BandSteering";

/// Set the `PRIV1` access-point MAC-filtering xpath.
const WIFI_AP_PRIV1_XPATH: &str = "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]";

/// Set the `RADIO2G4` advanced radio xpath.
const RADIO_ADVANCED_XPATH: &str = "Device/WiFi/Radios/Radio[Alias=\"RADIO2G4\"]";

/// Set the Wi-Fi resolution reads that every access-point leaf performs.
const WIFI_RESOLUTION_READS: [(&str, Fixture); 3] = [
    ("Device/WiFi/SSIDs", Fixture::CliWifiList),
    ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
    ("Device/WiFi/Radios", Fixture::CliWifiList),
];

/// Start one fake modem with the given get replies and one cache root.
fn start_with(
    label: &str,
    get_replies: &[(&str, Fixture)],
) -> Result<(tokio::runtime::Runtime, FakeModem, TempCacheRoot), Box<dyn std::error::Error>> {
    let (runtime, mut modem) = start_modem()?;
    for (xpath, fixture) in get_replies {
        modem.set_get_reply_for(xpath, *fixture);
    }
    let cache = TempCacheRoot::new(label)?;
    Ok((runtime, modem, cache))
}

/// Count the recorded actions that are writes or RPCs rather than reads.
fn count_write_actions(recorded: &[support::RecordedRequest]) -> usize {
    recorded
        .iter()
        .flat_map(|request| &request.methods)
        .filter(|method| !matches!(method.as_str(), "getValue" | "logIn" | "logOut"))
        .count()
}

/// Assert that one run sent no write or RPC action.
fn assert_no_write_actions(runtime: &tokio::runtime::Runtime, modem: &FakeModem) {
    assert_eq!(count_write_actions(&runtime.block_on(modem.recording())), 0);
}

/// Return one recorded request action at its position.
fn action_at(
    request: &support::RecordedRequest,
    index: usize,
) -> Result<&serde_json::Value, Box<dyn std::error::Error>> {
    request
        .request
        .pointer(&format!("/request/actions/{index}"))
        .ok_or_else(|| format!("no action at {index}").into())
}

#[test]
fn test_cli_host_rename_sets_the_friendly_name() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) =
        start_with("cli-host-rename", &[(HOSTS_READ_XPATH, Fixture::CliHosts)])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "rename", "1", "desk"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Hosts/Hosts/Host[@uid=\"1\"]/UserFriendlyName")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!("desk"))
    );
    Ok(())
}

#[test]
fn test_cli_host_set_type_sets_the_device_type() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-host-set-type",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "set-type", "1", "TV"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Hosts/Hosts/Host[@uid=\"1\"]/UserDeviceType")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!("TV"))
    );
    Ok(())
}

#[test]
fn test_cli_host_forget_deletes_the_host() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) =
        start_with("cli-host-forget", &[(HOSTS_READ_XPATH, Fixture::CliHosts)])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "forget", "1", "--yes"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "deleteChild"), 1);
    let write = one_request(&recorded, "deleteChild")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Hosts/Hosts/Host[@uid=\"1\"]")
    );
    Ok(())
}

#[test]
fn test_cli_host_forget_without_yes_exits_six_and_sends_no_delete()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-host-forget-no-yes",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "forget", "1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(6));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("confirmation_required")
    );
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "deleteChild"), 0);
    Ok(())
}

#[test]
fn test_cli_wifi_set_sends_only_the_supplied_parameters() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-wifi-set-partial",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "set", "WL_PRIV_5G", "--ssid", "home-2"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "setValue"), 1);
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/WiFi/SSIDs/SSID[Alias=\"WL_PRIV_5G\"]/SSID")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!("home-2"))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_set_without_options_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the oracle resolves the network, then reports the usage error.
    let (runtime, modem, cache) = start_with(
        "cli-wifi-set-empty",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "set", "WL_PRIV_5G"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("nothing to change; pass at least one option")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_radio_set_auto_channel_sets_the_auto_flag()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-radio-auto", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "radio-set", "RADIO5G", "--channel", "auto"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "getValue"), 0);
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/WiFi/Radios/Radio[Alias=\"RADIO5G\"]/AutoChannelEnable")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_radio_set_without_options_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-radio-empty", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "radio-set", "RADIO5G"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_radio_set_invalid_channel_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-radio-bad-channel", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "radio-set", "RADIO5G", "--channel", "wide"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_wps_starts_wps_on_the_access_point() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-wifi-wps",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "wps", "PRIV1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "startWPS")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({}))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_scan_returns_the_scan_action() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-scan", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "scan", "RADIO5G"])?;

    // Assert — the leaf returns the action ack, never a fabricated result.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "scanWifi")?;
    assert_eq!(write.xpath.as_deref(), Some("Device"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({"Radio": "RADIO5G"}))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_scan_defaults_to_radio2g4() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-scan-default", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "scan"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        action_at(one_request(&recorded, "scanWifi")?, 0)?.pointer("/parameters/Radio"),
        Some(&serde_json::json!("RADIO2G4"))
    );
    Ok(())
}

#[test]
fn test_cli_dhcp_reserve_adds_a_static_address() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dhcp-reserve", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["dhcp", "reserve", "AA:BB:CC:00:00:01", "192.0.2.50"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "addChild")?;
    assert_eq!(write.xpath.as_deref(), Some(STATIC_ADDRESSES_XPATH));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!({
            "StaticAddress": {
                "Enable": true,
                "Yiaddr": "192.0.2.50",
                "Chaddr": "AA:BB:CC:00:00:01",
            }
        }))
    );
    Ok(())
}

#[test]
fn test_cli_dhcp_reserve_resolves_a_non_mac_identifier() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-dhcp-reserve-host",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "reserve", "laptop", "192.0.2.50"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        action_at(one_request(&recorded, "addChild")?, 0)
            .ok()
            .and_then(|action| action
                .pointer("/parameters/value/StaticAddress/Chaddr")
                .cloned()),
        Some(serde_json::json!("AA:BB:CC:00:00:01"))
    );
    Ok(())
}

#[test]
fn test_cli_dhcp_reserve_mac_literal_normalises_to_upper_colons()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the oracle normalises the MAC on both paths
    // (`mac.upper().replace("-", ":")`, `cli.py:1059`), so a hyphenated
    // lower-case literal must reach the wire in colon form.
    let (runtime, modem, cache) = start_with("cli-dhcp-reserve-mac-literal", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["dhcp", "reserve", "aa-bb-cc-dd-ee-ff", "192.0.2.50"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        action_at(one_request(&recorded, "addChild")?, 0)
            .ok()
            .and_then(|action| action
                .pointer("/parameters/value/StaticAddress/Chaddr")
                .cloned()),
        Some(serde_json::json!("AA:BB:CC:DD:EE:FF"))
    );
    Ok(())
}

#[test]
fn test_cli_dhcp_reserve_host_without_phys_address_exits_four_and_sends_no_add()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the resolved host carries no `PhysAddress`; the reservation
    // must be a typed `Protocol` error, never `Chaddr: ""`.
    let (runtime, modem, cache) = start_with(
        "cli-dhcp-reserve-no-phys",
        &[(HOSTS_READ_XPATH, Fixture::CliHostsNoPhys)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "reserve", "tablet", "192.0.2.60"])?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("host has no physical address")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dhcp_unreserve_deletes_the_reservation() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-dhcp-unreserve",
        &[(STATIC_ADDRESSES_XPATH, Fixture::CliDhcpReservations)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "unreserve", "RES_1", "--yes"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "deleteChild")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some(
            "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/StaticAddresses/StaticAddress[Alias=\"RES_1\"]"
        )
    );
    Ok(())
}

#[test]
fn test_cli_dhcp_unreserve_without_yes_exits_six_and_sends_no_delete()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-dhcp-unreserve-no-yes",
        &[(STATIC_ADDRESSES_XPATH, Fixture::CliDhcpReservations)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "unreserve", "RES_1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(6));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "deleteChild"), 0);
    Ok(())
}

#[test]
fn test_cli_dhcp_unreserve_miss_exits_seven() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-dhcp-unreserve-miss",
        &[(STATIC_ADDRESSES_XPATH, Fixture::CliDhcpReservations)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "unreserve", "nobody", "--yes"])?;

    // Assert
    assert_eq!(output.status.code(), Some(7));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("no reservation matching 'nobody'")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dhcp_unreserve_row_without_alias_exits_four_and_sends_no_delete()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the row matches by `Yiaddr`, but it has no `Alias`, so the
    // delete would target `StaticAddress[Alias=""]`.
    let (runtime, modem, cache) = start_with(
        "cli-dhcp-unreserve-no-alias",
        &[(STATIC_ADDRESSES_XPATH, Fixture::CliDhcpReservationNoAlias)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "unreserve", "192.0.2.50", "--yes"])?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("reservation has no alias")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dhcp_set_sends_the_pool_changes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dhcp-set", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "dhcp",
            "set",
            "--start",
            "192.0.2.100",
            "--end",
            "192.0.2.200",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "setValue"), 2);
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        action_at(write, 0)?.pointer("/xpath"),
        Some(&serde_json::json!(
            "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/MinAddress"
        ))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/xpath"),
        Some(&serde_json::json!(
            "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/MaxAddress"
        ))
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!("192.0.2.100"))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!("192.0.2.200"))
    );
    Ok(())
}

#[test]
fn test_cli_dhcp_set_without_options_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dhcp-set-empty", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "set"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_portfw_add_creates_the_rule() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-portfw-add",
        &[(PORT_MAPPINGS_XPATH, Fixture::CliPortfwList)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["portfw", "add", "--ip", "192.0.2.10", "--ext-port", "443"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "addChild")?;
    assert_eq!(write.xpath.as_deref(), Some(PORT_MAPPINGS_XPATH));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value/PortMapping"),
        Some(&serde_json::json!({
            "Enable": true,
            "Service": "",
            "Protocol": "BOTH",
            "RemoteHost": "",
            "InternalClient": "192.0.2.10",
            "ExternalPort": 443,
            "ExternalPortEndRange": 443,
            "InternalPort": 443,
            "ExternalInterface": "Device/IP/Interfaces/Interface[IP_DATA]",
            "Alias": "PORTFW_RULE_2",
        }))
    );
    Ok(())
}

#[test]
fn test_cli_portfw_add_resolves_a_non_ip_identifier() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-portfw-add-host",
        &[
            (HOSTS_READ_XPATH, Fixture::CliHosts),
            (PORT_MAPPINGS_XPATH, Fixture::CliPortfwList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["portfw", "add", "--ip", "laptop", "--ext-port", "443"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        action_at(one_request(&recorded, "addChild")?, 0)
            .ok()
            .and_then(|action| action
                .pointer("/parameters/value/PortMapping/InternalClient")
                .cloned()),
        Some(serde_json::json!("192.0.2.10"))
    );
    Ok(())
}

#[test]
fn test_cli_portfw_add_host_without_ipv4_exits_four_and_sends_no_add()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — host uid 3 has no `IPAddress`; the rule must never fall back
    // to an empty `InternalClient`.
    let (runtime, modem, cache) = start_with(
        "cli-portfw-add-no-ip",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "portfw",
            "add",
            "--ip",
            "AA:BB:CC:00:00:03",
            "--ext-port",
            "443",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("host has no IPv4 address")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_portfw_add_invalid_ext_port_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-portfw-add-bad-port",
        &[(PORT_MAPPINGS_XPATH, Fixture::CliPortfwList)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["portfw", "add", "--ip", "192.0.2.10", "--ext-port", "web"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_portfw_rm_deletes_the_rules() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-portfw-rm", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["portfw", "rm", "1", "2", "--yes"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "deleteChild")?;
    assert_eq!(
        write.xpaths,
        [
            "Device/NAT/PortMappings/PortMapping[@uid=\"1\"]",
            "Device/NAT/PortMappings/PortMapping[@uid=\"2\"]",
        ]
    );
    Ok(())
}

#[test]
fn test_cli_portfw_rm_without_yes_exits_six_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the leaf sends no read before the gate.
    let (runtime, modem, cache) = start_with("cli-portfw-rm-no-yes", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["portfw", "rm", "1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(6));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("portfw rm is destructive; re-run with --yes (or --dry-run to preview)")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_portfw_enable_sets_the_enable_flag() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-portfw-enable", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["portfw", "enable", "1", "3"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpaths,
        [
            "Device/NAT/PortMappings/PortMapping[@uid=\"1\"]/Enable",
            "Device/NAT/PortMappings/PortMapping[@uid=\"3\"]/Enable",
        ]
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[test]
fn test_cli_portfw_disable_clears_the_enable_flag() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-portfw-disable", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["portfw", "disable", "2"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/NAT/PortMappings/PortMapping[@uid=\"2\"]/Enable")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    Ok(())
}

#[test]
fn test_cli_dmz_set_enables_the_dmz() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dmz-set", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dmz", "set", "192.0.2.20"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        action_at(write, 0)?.pointer("/xpath"),
        Some(&serde_json::json!(
            "Device/NAT/PortMappings/PortMapping[Service=\"DMZ\"]/InternalClient"
        ))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[test]
fn test_cli_dmz_set_resolves_a_host_identifier() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) =
        start_with("cli-dmz-set-host", &[(HOSTS_READ_XPATH, Fixture::CliHosts)])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dmz", "set", "laptop"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(
        action_at(one_request(&recorded, "setValue")?, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!("192.0.2.10"))
    );
    Ok(())
}

#[test]
fn test_cli_dmz_set_host_without_ipv4_exits_four_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — host uid 3 has no `IPAddress`; the target must be a typed
    // error, never `InternalClient: null` plus `Enable: true`.
    let (runtime, modem, cache) = start_with(
        "cli-dmz-set-no-ip",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dmz", "set", "AA:BB:CC:00:00:03"])?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("host has no IPv4 address")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dmz_off_disables_the_dmz() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dmz-off", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dmz", "off"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/NAT/PortMappings/PortMapping[Service=\"DMZ\"]/Enable")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    Ok(())
}

#[test]
fn test_cli_firewall_level_canonicalises_advanced() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-firewall-level", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["firewall", "level", "advanced"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(write.xpath.as_deref(), Some("Device/Firewall/Config"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!("Advanced"))
    );
    Ok(())
}

#[test]
fn test_cli_firewall_ping_sets_the_interface_flag() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-firewall-ping",
        &[(FIREWALL_INTERFACES_XPATH, Fixture::CliFirewallInterfaces)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["firewall", "ping", "on"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Firewall/Interfaces/Interface[@uid=\"1\"]/RespondToPing4")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[test]
fn test_cli_firewall_ping_v6_sets_respond_to_ping6() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-firewall-ping-v6",
        &[(FIREWALL_INTERFACES_XPATH, Fixture::CliFirewallInterfaces)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["firewall", "ping", "off", "--v6"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Firewall/Interfaces/Interface[@uid=\"1\"]/RespondToPing6")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    Ok(())
}

#[test]
fn test_cli_firewall_ping_unknown_interface_exits_seven() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-firewall-ping-miss",
        &[(FIREWALL_INTERFACES_XPATH, Fixture::CliFirewallInterfaces)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["firewall", "ping", "on", "--iface", "nope"])?;

    // Assert
    assert_eq!(output.status.code(), Some(7));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("not_found")
    );
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("no firewall interface matching 'nope'")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_ddns_set_sends_the_client_changes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-ddns-set", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["ddns", "set", "--service", "dyndns", "--username", "user"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "setValue"), 2);
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(
            "Device/Services/DynamicDNS/Services/Service[Name='dyndns']"
        ))
    );
    Ok(())
}

#[test]
fn test_cli_ddns_set_without_options_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-ddns-set-empty", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["ddns", "set"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_upnp_on_enables_upnp() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-upnp-on", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["upnp", "on"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpaths,
        ["Device/UPnP/Device/Enable", "Device/UPnP/Device/UPnPIGD",]
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[test]
fn test_cli_upnp_off_disables_upnp() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-upnp-off", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["upnp", "off"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpaths,
        ["Device/UPnP/Device/UPnPIGD", "Device/UPnP/Device/Enable",]
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    Ok(())
}

#[test]
fn test_cli_diag_ping_sends_the_ping_rpc() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a live run reads the interface uid first (`cli.py:1526`).
    let (runtime, modem, cache) = start_with(
        "cli-diag-ping",
        &[(DIAG_IFACE_UID_XPATH, Fixture::CliDiagIfaceUid)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "ping", "example.com"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "getValue"), 1);
    let write = one_request(&recorded, "ping")?;
    assert_eq!(write.xpath.as_deref(), Some("Device"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({
            "Host": "example.com",
            "Count": 4,
            "Protocol": "AUTO",
            "Interface": "Device.IP.Interface.4",
        }))
    );
    Ok(())
}

#[test]
fn test_cli_diag_traceroute_sends_the_trace_route_rpc() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a live run reads the interface uid first (`cli.py:1551`).
    let (runtime, modem, cache) = start_with(
        "cli-diag-traceroute",
        &[(DIAG_IFACE_UID_XPATH, Fixture::CliDiagIfaceUid)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "traceroute", "example.com"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "getValue"), 1);
    let write = one_request(&recorded, "traceRoute")?;
    assert_eq!(write.xpath.as_deref(), Some("Device"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({
            "Host": "example.com",
            "Protocol": "AUTO",
            "Count": 3,
            "Interface": "Device.IP.Interface.4",
        }))
    );
    Ok(())
}

#[test]
fn test_cli_diag_nslookup_sends_the_nslookup_rpc() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-nslookup", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "nslookup", "example.com"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "nslookup")?;
    assert_eq!(write.xpath.as_deref(), Some("Device"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({"Host": "example.com"}))
    );
    Ok(())
}

#[test]
fn test_cli_diag_arping_sends_the_arping_rpc() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-arping", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "arping"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "arping")?;
    assert_eq!(write.xpath.as_deref(), Some("Device"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({}))
    );
    Ok(())
}

#[test]
fn test_cli_diag_dhcp_servers_sends_the_dhcp_server_list_rpc()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-dhcp-servers", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "dhcp-servers"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "DhcpServerList")?;
    assert_eq!(write.xpath.as_deref(), Some("Device"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({}))
    );
    Ok(())
}

#[test]
fn test_cli_diag_speedtest_sends_the_speed_test_rpc() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-speedtest", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "speedtest"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "speedTestClient")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/IP/Diagnostics/SpeedTest")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({}))
    );
    Ok(())
}

#[test]
fn test_cli_diag_speedtest_servers_uses_the_list_method() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-speedtest-servers", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "speedtest", "--servers"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "SpeedTestGetServersList"), 1);
    Ok(())
}

// ---------------------------------------------------------------- RE8.P2 dry runs

#[test]
fn test_cli_host_rename_dry_run_matches_the_fixture_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-host-rename-dry",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "rename", "1", "desk", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(HOST_RENAME_DRY_RUN)?);
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_set_dry_run_matches_the_fixture_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-wifi-set-dry",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "wifi",
            "set",
            "WL_PRIV_5G",
            "--ssid",
            "home-2",
            "--enable",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(WIFI_SET_DRY_RUN)?);
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_set_password_dry_run_redacts_the_key_passphrase()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — key-suffix redaction misses `parameters.value`, so the write
    // preview redacts it from the xpath (`RD-10`).
    let (runtime, modem, cache) = start_with(
        "cli-wifi-set-password-dry",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "wifi",
            "set",
            "WL_PRIV_5G",
            "--password",
            "wpa-secret",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [
                {
                    "method": "setValue",
                    "xpath": "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/Security/KeyPassphrase",
                    "parameters": {"value": "***"},
                }
            ]
        })
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_radio_set_dry_run_matches_the_fixture_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-radio-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "wifi",
            "radio-set",
            "RADIO5G",
            "--channel",
            "auto",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(WIFI_RADIO_SET_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_scan_dry_run_matches_the_fixture_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-scan-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "scan", "RADIO5G", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(WIFI_SCAN_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_portfw_add_dry_run_matches_the_fixture_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-portfw-add-dry",
        &[(PORT_MAPPINGS_XPATH, Fixture::CliPortfwList)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "portfw",
            "add",
            "--ip",
            "192.0.2.10",
            "--ext-port",
            "443",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(PORTFW_ADD_DRY_RUN)?);
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_firewall_ping_dry_run_matches_the_fixture_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-firewall-ping-dry",
        &[(FIREWALL_INTERFACES_XPATH, Fixture::CliFirewallInterfaces)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["firewall", "ping", "on", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(FIREWALL_PING_DRY_RUN)?
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_diag_ping_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-ping-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "ping", "example.com", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(DIAG_PING_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_upnp_on_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-upnp-on-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["upnp", "on", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(UPNP_ON_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dhcp_set_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dhcp-set-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "dhcp",
            "set",
            "--start",
            "192.0.2.100",
            "--end",
            "192.0.2.200",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(DHCP_SET_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_ddns_set_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-ddns-set-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "ddns",
            "set",
            "--service",
            "dyndns",
            "--username",
            "user",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(DDNS_SET_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_ddns_set_password_dry_run_redacts_the_password()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — key-suffix redaction misses `parameters.value`, so the write
    // preview redacts it from the xpath (`RD-10`).
    let (runtime, modem, cache) = start_with("cli-ddns-set-password-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["ddns", "set", "--password", "ddns-secret", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [
                {
                    "method": "setValue",
                    "xpath": "Device/Services/DynamicDNS/Clients/Client[@uid=\"1\"]/Password",
                    "parameters": {"value": "***"},
                }
            ]
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_host_forget_dry_run_previews_the_delete_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the preview precedes the `--yes` check (`cli.py:129-140`).
    let (runtime, modem, cache) = start_with(
        "cli-host-forget-dry",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "forget", "1", "--dry-run"])?;

    // Assert — the leaf resolves the host first, and so does the oracle.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(HOST_FORGET_DRY_RUN)?);
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_set_password_sets_the_key_passphrase() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the root GUI password must not leak into the WPA passphrase.
    let (runtime, modem, cache) = start_with(
        "cli-wifi-set-password",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "set", "WL_PRIV_5G", "--password", "wpa-secret"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "setValue"), 1);
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/Security/KeyPassphrase")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!("wpa-secret"))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_set_without_ssid_alias_exits_four_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the SSID row has no `Alias`, so a write would target
    // `SSID[Alias=""]`; the target must refuse instead.
    let (runtime, modem, cache) = start_with(
        "cli-wifi-set-no-ssid-alias",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiSsidsNoAlias),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "set", "home-5g", "--ssid", "home-2"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("wifi network has no alias")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_set_without_access_point_alias_exits_four_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the access point row has no `Alias`, so a write would target
    // `AccessPoint[Alias=""]`.
    let (runtime, modem, cache) = start_with(
        "cli-wifi-set-no-ap-alias",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiApsNoAlias),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "set", "WL_PRIV_5G", "--password", "wpa-secret"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("wifi network has no access-point alias")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_wps_without_access_point_alias_exits_four_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `wps` addresses the access point only, and its alias is
    // missing from the projection.
    let (runtime, modem, cache) = start_with(
        "cli-wifi-wps-no-ap-alias",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiApsNoAlias),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act — the SSID name resolves the row even though its AP alias is absent.
    let output = run_leaf(&cache, &url, &["wifi", "wps", "home-5g"])?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("wifi network has no access-point alias")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

// ---------------------------------------------------------------- RE8.P3 system writes

/// Hold the `leds on --dry-run` shape fixture.
const LEDS_ON_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_leds_on_dry_run.json"
));

/// Hold the `leds off --dry-run` shape fixture.
const LEDS_OFF_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_leds_off_dry_run.json"
));

/// Hold the `system factory-reset --dry-run` shape fixture.
const FACTORY_RESET_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_system_factory_reset_dry_run.json"
));

/// Hold the `system factory-reset --mode --dry-run` shape fixture.
const FACTORY_RESET_MODE_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_system_factory_reset_mode_dry_run.json"
));

/// Hold the `system password --dry-run` shape fixture; its secret parameters
/// are redacted by the output pipeline.
const SYSTEM_PASSWORD_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_system_password_dry_run.json"
));

/// Hold the `system reboot --dry-run` shape fixture.
const SYSTEM_REBOOT_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_system_reboot_dry_run.json"
));

/// Set the exact RT06 dry-run bytes of `system reboot --dry-run`, including
/// the single trailing newline (`docs/spikes/06-reboot-dry-run.md:22-30`).
const REBOOT_DRY_RUN_BYTES: &[u8; 96] =
    b"{\"dry_run\":true,\"actions\":[{\"method\":\"reboot\",\"xpath\":\"Device\",\"parameters\":{\"source\":\"GUI\"}}]}\n";

/// Assert that a destructive leaf without `--yes` exits 6 and sends nothing.
///
/// Return the parsed stderr envelope so the caller can assert its message.
fn assert_missing_yes_exits_six_and_sends_nothing(
    output: &std::process::Output,
    runtime: &tokio::runtime::Runtime,
    modem: &FakeModem,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    assert_eq!(output.status.code(), Some(6));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("confirmation_required")
    );
    assert_no_requests(runtime, modem);
    Ok(envelope)
}

#[test]
fn test_cli_leds_on_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-leds-on-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["leds", "on", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(LEDS_ON_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_leds_off_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-leds-off-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["leds", "off", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(LEDS_OFF_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_leds_on_sends_one_set_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-leds-on", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["leds", "on"])?;

    // Assert — `on` clears power saving and needs no `--yes`.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "setValue"), 1);
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Managers/Led/LedPowerSaving")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    Ok(())
}

#[test]
fn test_cli_system_factory_reset_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-factory-reset-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["system", "factory-reset", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(FACTORY_RESET_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_system_factory_reset_mode_dry_run_matches_the_fixture()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-factory-reset-mode-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["system", "factory-reset", "--mode", "Services", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(FACTORY_RESET_MODE_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_system_factory_reset_without_yes_exits_six_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-factory-reset-no-yes", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["system", "factory-reset"])?;

    // Assert
    let envelope = assert_missing_yes_exits_six_and_sends_nothing(&output, &runtime, &modem)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("factory reset is destructive; re-run with --yes (or --dry-run to preview)")
    );
    Ok(())
}

#[test]
fn test_cli_system_factory_reset_with_yes_sends_one_reinitialize()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-factory-reset-yes", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["system", "factory-reset", "--yes"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "reinitialize"), 1);
    let write = one_request(&recorded, "reinitialize")?;
    assert_eq!(write.action_count, 1);
    assert_eq!(write.xpath.as_deref(), Some("Device"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({}))
    );
    Ok(())
}

#[test]
fn test_cli_system_password_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-password-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "system",
            "password",
            "--old",
            "oldpass",
            "--new",
            "newpass",
            "--dry-run",
        ],
    )?;

    // Assert — the output pipeline redacts both secret parameters.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(SYSTEM_PASSWORD_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_system_password_without_yes_exits_six_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-password-no-yes", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["system", "password", "--new", "newpass"])?;

    // Assert
    let envelope = assert_missing_yes_exits_six_and_sends_nothing(&output, &runtime, &modem)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("password change is destructive; re-run with --yes (or --dry-run to preview)")
    );
    Ok(())
}

#[test]
fn test_cli_system_password_without_yes_redacts_both_password_fields()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a confirmation is an error path, so the output pipeline never
    // runs on it; the gate itself must redact both fields.
    let (runtime, modem, cache) = start_with("cli-password-no-yes-redacted", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["system", "password", "--old", "OLD", "--new", "NEW"],
    )?;

    // Assert
    let envelope = assert_missing_yes_exits_six_and_sends_nothing(&output, &runtime, &modem)?;
    assert_eq!(
        envelope.pointer("/error/actions/0/parameters/OldPassword"),
        Some(&serde_json::json!("***"))
    );
    assert_eq!(
        envelope.pointer("/error/actions/0/parameters/NewPassword"),
        Some(&serde_json::json!("***"))
    );
    let stderr = String::from_utf8(output.stderr)?;
    assert!(!stderr.contains("OLD"));
    assert!(!stderr.contains("NEW"));
    Ok(())
}

#[test]
fn test_cli_system_password_with_yes_sends_one_change_clear_password()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — without `--old`, the resolved `--password` is the old password
    // (`cli.py:1651-1652`).
    let (runtime, modem, cache) = start_with("cli-password-yes", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["system", "password", "--new", "newpass", "--yes"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "changeClearPassword"), 1);
    let write = one_request(&recorded, "changeClearPassword")?;
    assert_eq!(write.action_count, 1);
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/UserAccounts/Users/User[Login=\"admin\"]")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters"),
        Some(&serde_json::json!({
            "OldPassword": TEST_PASSWORD,
            "NewPassword": "newpass",
        }))
    );
    Ok(())
}

#[test]
fn test_cli_system_password_old_flag_wins_over_the_configured_password()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-password-old-flag", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "system", "password", "--old", "oldpass", "--new", "newpass", "--yes",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "changeClearPassword")?;
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/OldPassword"),
        Some(&serde_json::json!("oldpass"))
    );
    Ok(())
}

#[test]
fn test_cli_system_reboot_dry_run_matches_rt06_bytes_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the fake modem is loopback-only, so this run cannot reach a
    // device even if the dry-run path tried to connect.
    let (runtime, modem, cache) = start_with("cli-system-reboot-dry-run", &[])?;
    let url = modem.url();
    assert!(url.starts_with("http://127.0.0.1:"));

    // Act
    let output = run_leaf(&cache, &url, &["system", "reboot", "--dry-run"])?;

    // Assert — the exact RT06 bytes plus one trailing LF, exit 0, nothing sent.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), REBOOT_DRY_RUN_BYTES);
    assert_eq!(output.stdout.len(), 96);
    assert_eq!(output.stderr.as_slice(), b"");
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(SYSTEM_REBOOT_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_system_reboot_without_yes_exits_six_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the fake modem binds 127.0.0.1 only.
    let (runtime, modem, cache) = start_with("cli-system-reboot-no-yes", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["system", "reboot"])?;

    // Assert
    let envelope = assert_missing_yes_exits_six_and_sends_nothing(&output, &runtime, &modem)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("reboot is destructive; re-run with --yes (or --dry-run to preview)")
    );
    Ok(())
}

#[test]
fn test_cli_system_reboot_with_yes_sends_one_reboot_action()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the fake modem binds 127.0.0.1 only. No live socket to a real
    // router is opened; the recording below is the whole network surface.
    let (runtime, modem, cache) = start_with("cli-system-reboot-yes", &[])?;
    let url = modem.url();
    assert!(url.starts_with("http://127.0.0.1:"));

    // Act
    let output = run_leaf(&cache, &url, &["system", "reboot", "--yes"])?;

    // Assert — exactly one recorded POST carries exactly one reboot action.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    assert_eq!(count_method(&recorded, "reboot"), 1);
    assert_eq!(
        recorded
            .iter()
            .filter(|request| request.methods.iter().any(|method| method == "reboot"))
            .count(),
        1
    );
    let write = one_request(&recorded, "reboot")?;
    assert_eq!(write.methods, ["reboot"]);
    assert_eq!(write.action_count, 1);
    assert_eq!(
        write
            .request
            .pointer("/request/actions")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(write.xpath.as_deref(), Some("Device"));
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/source"),
        Some(&serde_json::json!("GUI"))
    );
    Ok(())
}

#[test]
fn test_cli_batch_mixed_with_yes_sends_one_batch() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — one non-destructive setValue plus one destructive deleteChild.
    let (runtime, modem, cache) = start_with("cli-batch-mixed-yes", &[])?;
    let url = modem.url();
    let path = batch_file(&cache, "batch.json", BATCH_DESTRUCTIVE)?;

    // Act
    let output = run_leaf(&cache, &url, &["batch", path_arg(&path)?, "--yes"])?;

    // Assert — one request carries both actions in wire order.
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let batch = recorded
        .iter()
        .find(|request| request.action_count == 2)
        .ok_or("one two-action request")?;
    assert_eq!(batch.methods, ["setValue", "deleteChild"]);
    assert_eq!(count_method(&recorded, "setValue"), 1);
    assert_eq!(count_method(&recorded, "deleteChild"), 1);
    Ok(())
}

/// Name the signature of one functional test that returns a fallible result.
type FunctionalTest = fn() -> Result<(), Box<dyn std::error::Error>>;

/// Hold one entry of the write-path suite: a leaf and the named test that
/// proves it.
struct WriteLeaf {
    /// Set the human-readable leaf path.
    leaf: &'static str,
    /// Set the named functional test that proves the leaf.
    test_name: &'static str,
    /// Hold the test function, so a removed or renamed test fails to compile.
    #[expect(
        dead_code,
        reason = "the initializer pins the function, so a rename fails to compile"
    )]
    test: FunctionalTest,
}

/// Set the 47 write-surface leaves: 5 root writers, 30 group writers (the
/// three `system` leaves included), 9 additional modem controls, `leds`, and
/// the two session writers.
const WRITE_LEAVES: [WriteLeaf; 47] = [
    WriteLeaf {
        leaf: "set",
        test_name: "test_cli_set_str_emits_a_string_set_value",
        test: test_cli_set_str_emits_a_string_set_value,
    },
    WriteLeaf {
        leaf: "add",
        test_name: "test_cli_add_emits_an_add_child_action",
        test: test_cli_add_emits_an_add_child_action,
    },
    WriteLeaf {
        leaf: "delete",
        test_name: "test_cli_delete_with_yes_sends_exactly_one_action",
        test: test_cli_delete_with_yes_sends_exactly_one_action,
    },
    WriteLeaf {
        leaf: "rpc",
        test_name: "test_cli_rpc_key_value_parameters",
        test: test_cli_rpc_key_value_parameters,
    },
    WriteLeaf {
        leaf: "batch",
        test_name: "test_cli_batch_reports_per_action_outcomes",
        test: test_cli_batch_reports_per_action_outcomes,
    },
    WriteLeaf {
        leaf: "host rename",
        test_name: "test_cli_host_rename_sets_the_friendly_name",
        test: test_cli_host_rename_sets_the_friendly_name,
    },
    WriteLeaf {
        leaf: "host set-type",
        test_name: "test_cli_host_set_type_sets_the_device_type",
        test: test_cli_host_set_type_sets_the_device_type,
    },
    WriteLeaf {
        leaf: "host forget",
        test_name: "test_cli_host_forget_deletes_the_host",
        test: test_cli_host_forget_deletes_the_host,
    },
    WriteLeaf {
        leaf: "host block",
        test_name: "test_cli_host_block_writes_unblock_hours_count",
        test: test_cli_host_block_writes_unblock_hours_count,
    },
    WriteLeaf {
        leaf: "host unblock",
        test_name: "test_cli_host_unblock_writes_zero",
        test: test_cli_host_unblock_writes_zero,
    },
    WriteLeaf {
        leaf: "host hide",
        test_name: "test_cli_host_hide_writes_true",
        test: test_cli_host_hide_writes_true,
    },
    WriteLeaf {
        leaf: "host unhide",
        test_name: "test_cli_host_unhide_writes_false",
        test: test_cli_host_unhide_writes_false,
    },
    WriteLeaf {
        leaf: "wifi set",
        test_name: "test_cli_wifi_set_sends_only_the_supplied_parameters",
        test: test_cli_wifi_set_sends_only_the_supplied_parameters,
    },
    WriteLeaf {
        leaf: "wifi radio-set",
        test_name: "test_cli_wifi_radio_set_auto_channel_sets_the_auto_flag",
        test: test_cli_wifi_radio_set_auto_channel_sets_the_auto_flag,
    },
    WriteLeaf {
        leaf: "wifi wps",
        test_name: "test_cli_wifi_wps_starts_wps_on_the_access_point",
        test: test_cli_wifi_wps_starts_wps_on_the_access_point,
    },
    WriteLeaf {
        leaf: "wifi scan",
        test_name: "test_cli_wifi_scan_returns_the_scan_action",
        test: test_cli_wifi_scan_returns_the_scan_action,
    },
    WriteLeaf {
        leaf: "wifi steering set",
        test_name: "test_cli_wifi_steering_set_sends_the_changes",
        test: test_cli_wifi_steering_set_sends_the_changes,
    },
    WriteLeaf {
        leaf: "wifi mac-filter set",
        test_name: "test_cli_wifi_mac_filter_set_updates_mode_and_addresses",
        test: test_cli_wifi_mac_filter_set_updates_mode_and_addresses,
    },
    WriteLeaf {
        leaf: "dhcp reserve",
        test_name: "test_cli_dhcp_reserve_adds_a_static_address",
        test: test_cli_dhcp_reserve_adds_a_static_address,
    },
    WriteLeaf {
        leaf: "dhcp unreserve",
        test_name: "test_cli_dhcp_unreserve_deletes_the_reservation",
        test: test_cli_dhcp_unreserve_deletes_the_reservation,
    },
    WriteLeaf {
        leaf: "dhcp set",
        test_name: "test_cli_dhcp_set_sends_the_pool_changes",
        test: test_cli_dhcp_set_sends_the_pool_changes,
    },
    WriteLeaf {
        leaf: "portfw add",
        test_name: "test_cli_portfw_add_creates_the_rule",
        test: test_cli_portfw_add_creates_the_rule,
    },
    WriteLeaf {
        leaf: "portfw rm",
        test_name: "test_cli_portfw_rm_deletes_the_rules",
        test: test_cli_portfw_rm_deletes_the_rules,
    },
    WriteLeaf {
        leaf: "portfw enable",
        test_name: "test_cli_portfw_enable_sets_the_enable_flag",
        test: test_cli_portfw_enable_sets_the_enable_flag,
    },
    WriteLeaf {
        leaf: "portfw disable",
        test_name: "test_cli_portfw_disable_clears_the_enable_flag",
        test: test_cli_portfw_disable_clears_the_enable_flag,
    },
    WriteLeaf {
        leaf: "dmz set",
        test_name: "test_cli_dmz_set_enables_the_dmz",
        test: test_cli_dmz_set_enables_the_dmz,
    },
    WriteLeaf {
        leaf: "dmz off",
        test_name: "test_cli_dmz_off_disables_the_dmz",
        test: test_cli_dmz_off_disables_the_dmz,
    },
    WriteLeaf {
        leaf: "firewall level",
        test_name: "test_cli_firewall_level_canonicalises_advanced",
        test: test_cli_firewall_level_canonicalises_advanced,
    },
    WriteLeaf {
        leaf: "firewall ping",
        test_name: "test_cli_firewall_ping_sets_the_interface_flag",
        test: test_cli_firewall_ping_sets_the_interface_flag,
    },
    WriteLeaf {
        leaf: "firewall set",
        test_name: "test_cli_firewall_set_sends_both_flags",
        test: test_cli_firewall_set_sends_both_flags,
    },
    WriteLeaf {
        leaf: "time set",
        test_name: "test_cli_time_set_sends_the_changes",
        test: test_cli_time_set_sends_the_changes,
    },
    WriteLeaf {
        leaf: "dns set",
        test_name: "test_cli_dns_set_sends_the_changes",
        test: test_cli_dns_set_sends_the_changes,
    },
    WriteLeaf {
        leaf: "ddns set",
        test_name: "test_cli_ddns_set_sends_the_client_changes",
        test: test_cli_ddns_set_sends_the_client_changes,
    },
    WriteLeaf {
        leaf: "upnp on",
        test_name: "test_cli_upnp_on_enables_upnp",
        test: test_cli_upnp_on_enables_upnp,
    },
    WriteLeaf {
        leaf: "upnp off",
        test_name: "test_cli_upnp_off_disables_upnp",
        test: test_cli_upnp_off_disables_upnp,
    },
    WriteLeaf {
        leaf: "diag ping",
        test_name: "test_cli_diag_ping_sends_the_ping_rpc",
        test: test_cli_diag_ping_sends_the_ping_rpc,
    },
    WriteLeaf {
        leaf: "diag traceroute",
        test_name: "test_cli_diag_traceroute_sends_the_trace_route_rpc",
        test: test_cli_diag_traceroute_sends_the_trace_route_rpc,
    },
    WriteLeaf {
        leaf: "diag nslookup",
        test_name: "test_cli_diag_nslookup_sends_the_nslookup_rpc",
        test: test_cli_diag_nslookup_sends_the_nslookup_rpc,
    },
    WriteLeaf {
        leaf: "diag arping",
        test_name: "test_cli_diag_arping_sends_the_arping_rpc",
        test: test_cli_diag_arping_sends_the_arping_rpc,
    },
    WriteLeaf {
        leaf: "diag dhcp-servers",
        test_name: "test_cli_diag_dhcp_servers_sends_the_dhcp_server_list_rpc",
        test: test_cli_diag_dhcp_servers_sends_the_dhcp_server_list_rpc,
    },
    WriteLeaf {
        leaf: "diag speedtest",
        test_name: "test_cli_diag_speedtest_sends_the_speed_test_rpc",
        test: test_cli_diag_speedtest_sends_the_speed_test_rpc,
    },
    WriteLeaf {
        leaf: "system reboot",
        test_name: "test_cli_system_reboot_with_yes_sends_one_reboot_action",
        test: test_cli_system_reboot_with_yes_sends_one_reboot_action,
    },
    WriteLeaf {
        leaf: "system factory-reset",
        test_name: "test_cli_system_factory_reset_with_yes_sends_one_reinitialize",
        test: test_cli_system_factory_reset_with_yes_sends_one_reinitialize,
    },
    WriteLeaf {
        leaf: "system password",
        test_name: "test_cli_system_password_with_yes_sends_one_change_clear_password",
        test: test_cli_system_password_with_yes_sends_one_change_clear_password,
    },
    WriteLeaf {
        leaf: "leds",
        test_name: "test_cli_leds_on_sends_one_set_value",
        test: test_cli_leds_on_sends_one_set_value,
    },
    WriteLeaf {
        leaf: "login",
        test_name: "test_login_output_bytes",
        test: test_login_output_bytes,
    },
    WriteLeaf {
        leaf: "logout",
        test_name: "test_logout_clears_cache",
        test: test_logout_clears_cache,
    },
];

#[test]
fn test_cli_write_leaf_suite_names_every_registered_write_leaf()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `commands` prints one row per leaf of the clap tree, so the
    // suite is checked against the registered tree, not its own length.
    let cache = TempCacheRoot::new("cli-write-leaf-suite")?;
    let output = run_cli(&cache, &["commands"])?;
    assert_eq!(output.status.code(), Some(0));
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout)?;
    let registered: Vec<&str> = rows
        .iter()
        .filter_map(|row| row.get("cmd").and_then(serde_json::Value::as_str))
        .collect();

    // Act — every table leaf must exist in the registered clap tree.
    let missing: Vec<&str> = WRITE_LEAVES
        .iter()
        .map(|entry| entry.leaf)
        .filter(|leaf| !registered.contains(leaf))
        .collect();
    let mut leaves: Vec<&str> = WRITE_LEAVES.iter().map(|entry| entry.leaf).collect();
    leaves.sort_unstable();
    leaves.dedup();
    let mut names: Vec<&str> = WRITE_LEAVES.iter().map(|entry| entry.test_name).collect();
    names.sort_unstable();
    names.dedup();

    // Assert — no leaf is missing, no entry repeats, and every test is named.
    assert_eq!(missing, Vec::<&str>::new());
    assert_eq!(leaves.len(), WRITE_LEAVES.len());
    assert_eq!(names.len(), WRITE_LEAVES.len());
    assert!(
        WRITE_LEAVES
            .iter()
            .all(|entry| entry.test_name.starts_with("test_"))
    );
    Ok(())
}

// ------------------------------------------- RE8 dry-run proof gaps

/// Hold the `add --dry-run` shape fixture.
const ADD_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_add_dry_run.json"
));

/// Hold the `delete --dry-run` shape fixture.
const DELETE_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_delete_dry_run.json"
));

/// Hold the `host set-type --dry-run` shape fixture.
const HOST_SET_TYPE_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_host_set_type_dry_run.json"
));

/// Hold the `host forget --dry-run` shape fixture.
const HOST_FORGET_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_host_forget_dry_run.json"
));

/// Hold the `wifi wps --dry-run` shape fixture.
const WIFI_WPS_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_wifi_wps_dry_run.json"
));

/// Hold the `dhcp reserve --dry-run` shape fixture.
const DHCP_RESERVE_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_dhcp_reserve_dry_run.json"
));

/// Hold the `dhcp unreserve --dry-run` shape fixture.
const DHCP_UNRESERVE_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_dhcp_unreserve_dry_run.json"
));

/// Hold the `portfw rm --dry-run` shape fixture.
const PORTFW_RM_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_portfw_rm_dry_run.json"
));

/// Hold the `portfw enable --dry-run` shape fixture.
const PORTFW_ENABLE_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_portfw_enable_dry_run.json"
));

/// Hold the `portfw disable --dry-run` shape fixture.
const PORTFW_DISABLE_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_portfw_disable_dry_run.json"
));

/// Hold the `dmz set --dry-run` shape fixture.
const DMZ_SET_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_dmz_set_dry_run.json"
));

/// Hold the `dmz off --dry-run` shape fixture.
const DMZ_OFF_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_dmz_off_dry_run.json"
));

/// Hold the `firewall level --dry-run` shape fixture.
const FIREWALL_LEVEL_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_firewall_level_dry_run.json"
));

/// Hold the `upnp off --dry-run` shape fixture.
const UPNP_OFF_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_upnp_off_dry_run.json"
));

/// Hold the `diag traceroute --dry-run` shape fixture.
const DIAG_TRACEROUTE_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_diag_traceroute_dry_run.json"
));

/// Hold the `diag nslookup --dry-run` shape fixture.
const DIAG_NSLOOKUP_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_diag_nslookup_dry_run.json"
));

/// Hold the `diag arping --dry-run` shape fixture.
const DIAG_ARPING_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_diag_arping_dry_run.json"
));

/// Hold the `diag dhcp-servers --dry-run` shape fixture.
const DIAG_DHCP_SERVERS_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_diag_dhcp_servers_dry_run.json"
));

/// Hold the `diag speedtest --dry-run` shape fixture.
const DIAG_SPEEDTEST_DRY_RUN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_diag_speedtest_dry_run.json"
));

#[test]
fn test_cli_add_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-add-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "add",
            "Device/NAT/PortMappings",
            r#"{"PortMapping":{"Description":"x"}}"#,
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(ADD_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_host_set_type_dry_run_matches_the_fixture_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the leaf resolves the host first, and so does the oracle, so
    // this asserts zero WRITE actions rather than zero requests.
    let (runtime, modem, cache) = start_with(
        "cli-host-set-type-dry-run",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "set-type", "1", "TV", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(HOST_SET_TYPE_DRY_RUN)?
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_wps_dry_run_matches_the_fixture_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the leaf resolves the access point first, and so does the
    // oracle, so this asserts zero WRITE actions rather than zero requests.
    let (runtime, modem, cache) = start_with(
        "cli-wifi-wps-dry-run",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "wps", "PRIV1", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(WIFI_WPS_DRY_RUN)?);
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dhcp_reserve_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a MAC literal skips the host read; the fixture also pins the
    // oracle's upper-case colon normalisation (`cli.py:1059`).
    let (runtime, modem, cache) = start_with("cli-dhcp-reserve-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "dhcp",
            "reserve",
            "aa-bb-cc-dd-ee-ff",
            "192.0.2.50",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(DHCP_RESERVE_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dhcp_unreserve_dry_run_matches_the_fixture_and_sends_no_write()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the leaf resolves the reservation first, and so does the
    // oracle, so this asserts zero WRITE actions rather than zero requests.
    let (runtime, modem, cache) = start_with(
        "cli-dhcp-unreserve-dry-run",
        &[(STATIC_ADDRESSES_XPATH, Fixture::CliDhcpReservations)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dhcp", "unreserve", "RES_1", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(DHCP_UNRESERVE_DRY_RUN)?
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_portfw_rm_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-portfw-rm-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["portfw", "rm", "1", "2", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(PORTFW_RM_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_portfw_enable_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-portfw-enable-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["portfw", "enable", "1", "3", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(PORTFW_ENABLE_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_portfw_disable_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-portfw-disable-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["portfw", "disable", "2", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(PORTFW_DISABLE_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dmz_set_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — an IPv4 literal skips the host read.
    let (runtime, modem, cache) = start_with("cli-dmz-set-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dmz", "set", "192.0.2.20", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(DMZ_SET_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dmz_off_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dmz-off-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dmz", "off", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(DMZ_OFF_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_firewall_level_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-firewall-level-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["firewall", "level", "advanced", "--dry-run"],
    )?;

    // Assert — the preview carries the canonical `Advanced` value.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(FIREWALL_LEVEL_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_upnp_off_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-upnp-off-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["upnp", "off", "--dry-run"])?;

    // Assert — the action order is `UPnPIGD` then `Enable` (`cli.py:1438-1439`).
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(UPNP_OFF_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_diag_traceroute_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a dry run prints the interface placeholder without a read.
    let (runtime, modem, cache) = start_with("cli-diag-traceroute-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["diag", "traceroute", "example.com", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(DIAG_TRACEROUTE_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_diag_nslookup_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-nslookup-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["diag", "nslookup", "example.com", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(DIAG_NSLOOKUP_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_diag_arping_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-arping-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "arping", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)?, fixture_payload(DIAG_ARPING_DRY_RUN)?);
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_diag_dhcp_servers_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-dhcp-servers-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "dhcp-servers", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(DIAG_DHCP_SERVERS_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_diag_speedtest_dry_run_matches_the_fixture_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-diag-speedtest-dry-run", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["diag", "speedtest", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        fixture_payload(DIAG_SPEEDTEST_DRY_RUN)?
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_system_password_dry_run_with_show_secrets_reveals_both_passwords()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `--show-secrets` is the explicit opt-in to the real values.
    let (runtime, modem, cache) = start_with("cli-password-dry-run-secrets", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "system",
            "password",
            "--old",
            "oldpass",
            "--new",
            "newpass",
            "--dry-run",
            "--show-secrets",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [{
                "method": "changeClearPassword",
                "xpath": "Device/UserAccounts/Users/User[Login=\"admin\"]",
                "parameters": {"OldPassword": "oldpass", "NewPassword": "newpass"},
            }],
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

// -------------------------------------------- additional modem controls (Phase 4A)

/// Start one fake modem with the Wi-Fi resolution reads and one AP reply.
fn start_wifi_ap(
    label: &str,
) -> Result<(tokio::runtime::Runtime, FakeModem, TempCacheRoot), Box<dyn std::error::Error>> {
    start_with(
        label,
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
            (WIFI_AP_PRIV1_XPATH, Fixture::CliWifiApMacFilter),
        ],
    )
}

#[test]
fn test_cli_wifi_steering_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-wifi-steering-show",
        &[(BAND_STEERING_XPATH, Fixture::CliBandSteering)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "steering", "show"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "enable": true,
            "status": "DISABLED",
            "bsd_scheme": 2,
            "bss_transition": true,
            "legacy_band_steering": true,
            "bounce_detection": {
                "window_time": 180,
                "counts": 2,
                "dwell_time": 1800,
            },
            "phy_rate": 0,
            "airtime_slowest_link": 0,
            "message_level_debug": false,
        })
    );
    assert_eq!(output.stderr.as_slice(), b"");
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_steering_show_human_default_renders_key_values()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "cli-wifi-steering-show-human",
        &[(BAND_STEERING_XPATH, Fixture::CliBandSteering)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["wifi", "steering", "show"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("enable:"));
    assert!(stdout.contains("status:"));
    assert!(stdout.contains("DISABLED"));
    assert!(stdout.contains("bounce_detection:"));
    assert!(!stdout.contains('{'));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one functional test asserts every written steering action"
)]
fn test_cli_wifi_steering_set_sends_the_changes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-steering-set", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "wifi",
            "steering",
            "set",
            "--enable",
            "--bsd-scheme",
            "2",
            "--bss-transition",
            "off",
            "--bounce-window",
            "180",
            "--debug",
            "on",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(write.action_count, 5);
    assert_eq!(
        write.xpaths,
        vec![
            "Device/WiFi/BandSteering/Enable",
            "Device/WiFi/BandSteering/BsdParameters/BsdScheme",
            "Device/WiFi/BandSteering/BsdParameters/BSSTransition",
            "Device/WiFi/BandSteering/BsdParameters/BounceDetection/WindowTime",
            "Device/WiFi/BandSteering/BsdParameters/MessageLevelDebug",
        ]
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!(2))
    );
    assert_eq!(
        action_at(write, 2)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    assert_eq!(
        action_at(write, 3)?.pointer("/parameters/value"),
        Some(&serde_json::json!(180))
    );
    assert_eq!(
        action_at(write, 4)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_steering_set_dry_run_previews_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-steering-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "steering", "set", "--disable", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [{
                "method": "setValue",
                "xpath": "Device/WiFi/BandSteering/Enable",
                "parameters": {"value": false},
            }],
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_steering_set_without_options_exits_two() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-steering-empty", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "steering", "set"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("nothing to change; pass at least one option")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_steering_set_invalid_number_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-steering-bad-number", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "steering", "set", "--bsd-scheme", "-1"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("not an unsigned integer: -1")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_steering_set_human_default_renders_ok() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-steering-set-human", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["wifi", "steering", "set", "--enable"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"ok\n");
    assert_eq!(
        count_method(&runtime.block_on(modem.recording()), "setValue"),
        1
    );
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_wifi_ap("cli-wifi-mac-filter-show")?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "mac-filter", "show", "PRIV1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "mode": "BLACKLIST",
            "mac_addresses": ["aa:bb:cc:00:00:01", "aa:bb:cc:00:00:09"],
        })
    );
    assert_eq!(output.stderr.as_slice(), b"");
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_show_accepts_network_identifier()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_wifi_ap("cli-wifi-mac-filter-show-net")?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "mac-filter", "show", "WL_PRIV_5G"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "mode": "BLACKLIST",
            "mac_addresses": ["aa:bb:cc:00:00:01", "aa:bb:cc:00:00:09"],
        })
    );
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_set_updates_mode_and_addresses()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_wifi_ap("cli-wifi-mac-filter-set")?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "wifi",
            "mac-filter",
            "set",
            "PRIV1",
            "--mode",
            "whitelist",
            "--add",
            "AA-BB-CC-00-00-02",
            "--remove",
            "aa:bb:cc:00:00:01",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(write.action_count, 2);
    assert_eq!(
        action_at(write, 0)?.pointer("/xpath"),
        Some(&serde_json::json!(
            "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/MACFiltering/Mode"
        ))
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!("WHITELIST"))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/xpath"),
        Some(&serde_json::json!(
            "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/MACFiltering/MACAddresses"
        ))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!([
            "aa:bb:cc:00:00:09",
            "aa:bb:cc:00:00:02"
        ]))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_set_clear_writes_empty_array() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem, cache) = start_wifi_ap("cli-wifi-mac-filter-clear")?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "mac-filter", "set", "PRIV1", "--clear"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!([]))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_set_dry_run_sends_no_write() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_wifi_ap("cli-wifi-mac-filter-dry")?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "mac-filter", "set", "PRIV1", "--clear", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [{
                "method": "setValue",
                "xpath": "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/MACFiltering/MACAddresses",
                "parameters": {"value": []},
            }],
        })
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_set_without_options_exits_two() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-mac-filter-empty", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "mac-filter", "set", "PRIV1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_set_invalid_mac_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_wifi_ap("cli-wifi-mac-filter-bad-mac")?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "mac-filter", "set", "PRIV1", "--add", "nope"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("not a MAC address: nope")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_set_invalid_mode_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_wifi_ap("cli-wifi-mac-filter-bad-mode")?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "mac-filter", "set", "PRIV1", "--mode", "yellow"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("invalid MAC filter mode: yellow")
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_set_ap_extras_sends_the_ap_flags() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-set-ap-extras", &WIFI_RESOLUTION_READS)?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "wifi",
            "set",
            "WL_PRIV_5G",
            "--wmm",
            "off",
            "--uapsd",
            "on",
            "--direct-multicast",
            "off",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    let ap = "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]";
    assert_eq!(write.action_count, 3);
    assert_eq!(
        action_at(write, 0)?.pointer("/xpath"),
        Some(&serde_json::json!(format!("{ap}/WMMEnable")))
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        action_at(write, 2)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_set_ap_extras_dry_run_sends_no_write() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-set-ap-extras-dry", &WIFI_RESOLUTION_READS)?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "set", "WL_PRIV_5G", "--wmm", "off", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [{
                "method": "setValue",
                "xpath": "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/WMMEnable",
                "parameters": {"value": false},
            }],
        })
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_radio_advanced() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-wifi-radio-advanced",
        &[(RADIO_ADVANCED_XPATH, Fixture::CliRadioAdvanced)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["wifi", "radio-advanced", "RADIO2G4"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "auto_channel_refresh_period": 900,
            "extension_channel": "AUTO",
            "guard_interval": "AUTO",
            "beacon_period": 100,
            "dtim_period": 1,
            "fragmentation_threshold": 2346,
            "rts_threshold": 2347,
            "retry_limit": 7,
            "long_retry_limit": 6,
            "preamble_type": "AUTO",
            "packet_aggregation_enable": true,
            "mcs": -1,
        })
    );
    assert_eq!(output.stderr.as_slice(), b"");
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_radio_advanced_human_default_renders_key_values()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "cli-wifi-radio-advanced-human",
        &[(RADIO_ADVANCED_XPATH, Fixture::CliRadioAdvanced)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["wifi", "radio-advanced", "RADIO2G4"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("guard_interval:"));
    assert!(stdout.contains("AUTO"));
    assert!(stdout.contains("mcs:"));
    assert!(stdout.contains("-1"));
    assert!(!stdout.contains('{'));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one functional test asserts every advanced radio-set action"
)]
fn test_cli_wifi_radio_set_advanced_settings_sends_the_actions()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-radio-advanced-set", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "wifi",
            "radio-set",
            "RADIO2G4",
            "--auto-channel-refresh",
            "900",
            "--extension-channel",
            "above",
            "--guard-interval",
            "1xltf_0_8us",
            "--beacon-period",
            "100",
            "--dtim-period",
            "1",
            "--frag-threshold",
            "2346",
            "--rts-threshold",
            "2347",
            "--retry-limit",
            "7",
            "--long-retry-limit",
            "6",
            "--preamble",
            "short",
            "--packet-aggregation",
            "on",
            "--mcs",
            "-1",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    let radio = "Device/WiFi/Radios/Radio[Alias=\"RADIO2G4\"]";
    assert_eq!(write.action_count, 12);
    assert_eq!(
        write.xpaths,
        vec![
            format!("{radio}/AutoChannelRefreshPeriod"),
            format!("{radio}/ExtensionChannel"),
            format!("{radio}/GuardInterval"),
            format!("{radio}/BeaconPeriod"),
            format!("{radio}/DTIMPeriod"),
            format!("{radio}/FragmentationThreshold"),
            format!("{radio}/RTSThreshold"),
            format!("{radio}/RetryLimit"),
            format!("{radio}/LongRetryLimit"),
            format!("{radio}/PreambleType"),
            format!("{radio}/PacketAggregationEnable"),
            format!("{radio}/MCS"),
        ]
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(900))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!("ABOVECONTROLCHANNEL"))
    );
    assert_eq!(
        action_at(write, 2)?.pointer("/parameters/value"),
        Some(&serde_json::json!("1XLTF_0_8US"))
    );
    assert_eq!(
        action_at(write, 9)?.pointer("/parameters/value"),
        Some(&serde_json::json!("SHORT"))
    );
    assert_eq!(
        action_at(write, 10)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        action_at(write, 11)?.pointer("/parameters/value"),
        Some(&serde_json::json!(-1))
    );
    Ok(())
}

#[test]
fn test_cli_wifi_radio_set_advanced_dry_run_sends_nothing() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-radio-advanced-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "wifi",
            "radio-set",
            "RADIO2G4",
            "--guard-interval",
            "auto",
            "--mcs",
            "-1",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [
                {
                    "method": "setValue",
                    "xpath": "Device/WiFi/Radios/Radio[Alias=\"RADIO2G4\"]/GuardInterval",
                    "parameters": {"value": "AUTO"},
                },
                {
                    "method": "setValue",
                    "xpath": "Device/WiFi/Radios/Radio[Alias=\"RADIO2G4\"]/MCS",
                    "parameters": {"value": -1},
                },
            ],
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_radio_set_invalid_enum_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-radio-bad-enum", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "wifi",
            "radio-set",
            "RADIO2G4",
            "--guard-interval",
            "250nsec",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("invalid guard interval: 250nsec")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_wifi_radio_set_invalid_number_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-wifi-radio-bad-number", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["wifi", "radio-set", "RADIO2G4", "--mcs", "wide"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("not an integer: wide")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_host_block_writes_unblock_hours_count() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) =
        start_with("cli-host-block", &[(HOSTS_READ_XPATH, Fixture::CliHosts)])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "block", "laptop", "--hours", "4"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Hosts/Hosts/Host[@uid=\"1\"]/UnblockHoursCount")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(4))
    );
    Ok(())
}

#[test]
fn test_cli_host_block_negative_hours_exits_two_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-host-block-negative",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "block", "laptop", "--hours", "-1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("not an unsigned integer: -1")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_host_block_dry_run_sends_no_write() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with(
        "cli-host-block-dry",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["host", "block", "laptop", "--hours", "4", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [{
                "method": "setValue",
                "xpath": "Device/Hosts/Hosts/Host[@uid=\"1\"]/UnblockHoursCount",
                "parameters": {"value": 4},
            }],
        })
    );
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_host_block_human_default_renders_ok() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "cli-host-block-human",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["host", "block", "laptop", "--hours", "4"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"ok\n");
    Ok(())
}

#[test]
fn test_cli_host_unblock_writes_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) =
        start_with("cli-host-unblock", &[(HOSTS_READ_XPATH, Fixture::CliHosts)])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "unblock", "laptop"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Hosts/Hosts/Host[@uid=\"1\"]/UnblockHoursCount")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(0))
    );
    Ok(())
}

#[test]
fn test_cli_host_hide_writes_true() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) =
        start_with("cli-host-hide", &[(HOSTS_READ_XPATH, Fixture::CliHosts)])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "hide", "laptop"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Hosts/Hosts/Host[@uid=\"1\"]/Hidden")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[test]
fn test_cli_host_unhide_writes_false() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) =
        start_with("cli-host-unhide", &[(HOSTS_READ_XPATH, Fixture::CliHosts)])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "unhide", "laptop"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/Hosts/Hosts/Host[@uid=\"1\"]/Hidden")
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    Ok(())
}

#[test]
fn test_cli_host_show_keeps_control_fields() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the raw wire host already carries the control leaves.
    let (runtime, modem, cache) = start_with(
        "cli-host-show-controls",
        &[(HOSTS_READ_XPATH, Fixture::CliHostShowControls)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["host", "show", "laptop"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let row = stdout_json(&output)?;
    assert_eq!(
        row.get("UserFriendlyName"),
        Some(&serde_json::json!("laptop"))
    );
    assert_eq!(row.get("UnblockHoursCount"), Some(&serde_json::json!(4)));
    assert_eq!(row.get("BlacklistStatus"), Some(&serde_json::json!(true)));
    assert_eq!(row.get("Hidden"), Some(&serde_json::json!(true)));
    assert_eq!(output.stderr.as_slice(), b"");
    assert_no_write_actions(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_firewall_set_sends_both_flags() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-firewall-set", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "firewall",
            "set",
            "--port-scan-detection",
            "on",
            "--block-fragmented",
            "off",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(write.action_count, 2);
    assert_eq!(
        action_at(write, 0)?.pointer("/xpath"),
        Some(&serde_json::json!("Device/Firewall/PortScanDetection"))
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/xpath"),
        Some(&serde_json::json!(
            "Device/Firewall/BlockFragmentedIPPackets"
        ))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    Ok(())
}

#[test]
fn test_cli_firewall_set_without_options_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-firewall-set-empty", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["firewall", "set"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("nothing to change; pass at least one option")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_firewall_set_dry_run_sends_nothing() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-firewall-set-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "firewall",
            "set",
            "--port-scan-detection",
            "on",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [{
                "method": "setValue",
                "xpath": "Device/Firewall/PortScanDetection",
                "parameters": {"value": true},
            }],
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_firewall_set_dry_run_human_default_previews_the_actions()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with("cli-firewall-set-dry-human", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(
        &cache,
        &url,
        &[
            "firewall",
            "set",
            "--port-scan-detection",
            "on",
            "--dry-run",
        ],
    )?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("would send:"));
    assert!(stdout.contains("setValue"));
    assert!(stdout.contains("Device/Firewall/PortScanDetection"));
    assert!(stdout.contains("value=true"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

// -------------------------------------------- time and DNS controls (Phase 4B)

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one functional test asserts every written time action"
)]
fn test_cli_time_set_sends_the_changes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-time-set", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "time",
            "set",
            "--enable",
            "--server",
            "2",
            "ntp2.example",
            "--server",
            "1",
            "ntp1.example",
            "--timezone",
            "EST5EDT,M3.2.0,M11.1.0",
            "--sync-interval",
            "24",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(write.action_count, 5);
    assert_eq!(
        write.xpaths,
        vec![
            "Device/Time/Enable",
            "Device/Time/NTPServer1",
            "Device/Time/NTPServer2",
            "Device/Time/LocalTimeZone",
            "Device/Time/NTPSyncInterval",
        ]
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!("ntp1.example"))
    );
    assert_eq!(
        action_at(write, 2)?.pointer("/parameters/value"),
        Some(&serde_json::json!("ntp2.example"))
    );
    assert_eq!(
        action_at(write, 3)?.pointer("/parameters/value"),
        Some(&serde_json::json!("EST5EDT,M3.2.0,M11.1.0"))
    );
    assert_eq!(
        action_at(write, 4)?.pointer("/parameters/value"),
        Some(&serde_json::json!(24))
    );
    Ok(())
}

#[test]
fn test_cli_time_set_dry_run_previews_and_sends_nothing() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem, cache) = start_with("cli-time-set-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["time", "set", "--disable", "--dry-run"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [{
                "method": "setValue",
                "xpath": "Device/Time/Enable",
                "parameters": {"value": false},
            }],
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_time_set_without_options_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-time-set-empty", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["time", "set"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("nothing to change; pass at least one option")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_time_set_invalid_server_number_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-time-set-bad-server", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["time", "set", "--server", "6", "ntp.example"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("NTP server number must be 1 to 5: 6")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_time_set_empty_host_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-time-set-empty-host", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["time", "set", "--server", "1", ""])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("NTP server 1 host is empty")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_time_set_human_default_renders_ok() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-time-set-human", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["time", "set", "--enable"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"ok\n");
    assert_eq!(
        count_method(&runtime.block_on(modem.recording()), "setValue"),
        1
    );
    Ok(())
}

#[test]
fn test_cli_dns_read_human_default_renders_forwardings() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with("cli-dns-human", &[("Device/DNS", Fixture::CliDns)])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["dns"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("forwardings:"));
    assert!(stdout.contains("9.9.9.9"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one functional test asserts every written DNS action"
)]
fn test_cli_dns_set_sends_the_changes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "dns",
            "set",
            "--relay-enable",
            "--client-disable",
            "--cache-size",
            "150",
            "--forward-uid",
            "1",
            "--forward-server",
            "9.9.9.9",
            "--forward-enable",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "setValue")?;
    assert_eq!(write.action_count, 5);
    assert_eq!(
        write.xpaths,
        vec![
            "Device/DNS/Relay/Enable",
            "Device/DNS/Client/Enable",
            "Device/DNS/Relay/CacheSize",
            "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]/DNSServer",
            "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]/Enable",
        ]
    );
    assert_eq!(
        action_at(write, 0)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        action_at(write, 1)?.pointer("/parameters/value"),
        Some(&serde_json::json!(false))
    );
    assert_eq!(
        action_at(write, 2)?.pointer("/parameters/value"),
        Some(&serde_json::json!(150))
    );
    assert_eq!(
        action_at(write, 3)?.pointer("/parameters/value"),
        Some(&serde_json::json!("9.9.9.9"))
    );
    assert_eq!(
        action_at(write, 4)?.pointer("/parameters/value"),
        Some(&serde_json::json!(true))
    );
    Ok(())
}

#[test]
fn test_cli_dns_set_dry_run_sends_nothing() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "dns",
            "set",
            "--relay-disable",
            "--cache-size",
            "150",
            "--dry-run",
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [
                {
                    "method": "setValue",
                    "xpath": "Device/DNS/Relay/Enable",
                    "parameters": {"value": false},
                },
                {
                    "method": "setValue",
                    "xpath": "Device/DNS/Relay/CacheSize",
                    "parameters": {"value": 150},
                },
            ],
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dns_set_forward_remove_dry_run_previews_without_yes()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-remove-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["dns", "set", "--forward-remove", "1", "--dry-run"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_json(&output)?,
        serde_json::json!({
            "dry_run": true,
            "actions": [{
                "method": "deleteChild",
                "xpath": "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]",
            }],
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dns_set_forward_remove_without_yes_exits_six_and_sends_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-remove", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dns", "set", "--forward-remove", "1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(6));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope,
        serde_json::json!({
            "error": {
                "type": "confirmation_required",
                "message": "dns set is destructive; re-run with --yes (or --dry-run to preview)",
                "actions": [{
                    "method": "deleteChild",
                    "xpath": "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]",
                }],
            }
        })
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dns_set_forward_remove_with_yes_sends_delete_child()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-remove-yes", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["dns", "set", "--forward-remove", "1", "--yes"],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"{\"ok\":true}\n");
    let recorded = runtime.block_on(modem.recording());
    let write = one_request(&recorded, "deleteChild")?;
    assert_eq!(write.action_count, 1);
    assert_eq!(
        write.xpath.as_deref(),
        Some("Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]")
    );
    Ok(())
}

#[test]
fn test_cli_dns_set_without_options_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-empty", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dns", "set"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("nothing to change; pass at least one option")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dns_set_invalid_forward_server_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-empty-server", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &["dns", "set", "--forward-uid", "1", "--forward-server", ""],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("forwarding server is empty")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dns_set_forward_server_too_long_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-long-server", &[])?;
    let url = modem.url();
    let long_server = "a".repeat(46);

    // Act
    let output = run_leaf(
        &cache,
        &url,
        &[
            "dns",
            "set",
            "--forward-uid",
            "1",
            "--forward-server",
            &long_server,
        ],
    )?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("forwarding server is longer than 45 characters")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dns_set_invalid_cache_size_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-bad-cache", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dns", "set", "--cache-size", "-1"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str),
        Some("not an unsigned integer: -1")
    );
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dns_set_forward_server_without_uid_exits_two() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-no-uid", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf(&cache, &url, &["dns", "set", "--forward-server", "9.9.9.9"])?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_no_requests(&runtime, &modem);
    Ok(())
}

#[test]
fn test_cli_dns_set_human_default_renders_ok() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (runtime, modem, cache) = start_with("cli-dns-set-human", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["dns", "set", "--relay-enable"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"ok\n");
    assert_eq!(
        count_method(&runtime.block_on(modem.recording()), "setValue"),
        1
    );
    Ok(())
}

// -------------------------------------------- Phase 5 bespoke human views

#[test]
fn test_cli_status_human_default_renders_labels_and_no_ansi()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::CliStatus);
    modem.set_get_reply_for(WAN_XPATH, Fixture::CliStatus);
    modem.set_get_reply_for(
        "Device/Optical/Interfaces/Interface[@uid=\"1\"]",
        Fixture::CliStatus,
    );
    modem.set_get_reply_for("Device/WiFi/SSIDs", Fixture::CliStatus);
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliStatus);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-status")?;

    // Act
    let output = run_leaf_human(&cache, &url, &["status"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.starts_with("FAST3896  firmware sw1.2.3  serial SER-1\n"));
    assert!(stdout.contains("uptime: 1h 0m 0s"));
    assert!(stdout.contains("status:  UP"));
    assert!(stdout.contains("rx:     -19.8 dBm"));
    assert!(stdout.contains("RADIO2G4  home  true  UP"));
    assert!(stdout.contains("hosts: 1 active, 2 known"));
    assert!(!stdout.starts_with('{'));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_info_human_default_renders_device_memory_and_cpu()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) =
        start_with("human-info", &[("Device/DeviceInfo", Fixture::CliInfo)])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["info"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("device:"));
    assert!(stdout.contains("ModelName:       FAST3896"));
    assert!(stdout.contains("memory:"));
    assert!(stdout.contains("cpu: 12%"));
    assert!(stdout.contains("temperatures: 42"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_hosts_human_default_renders_table() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) =
        start_with("human-hosts", &[("Device/Hosts/Hosts", Fixture::CliHosts)])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["hosts"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.starts_with("uid  name"));
    assert!(stdout.contains("laptop"));
    assert!(stdout.contains("COMPUTER"));
    assert!(stdout.contains("1h 0m 0s"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_wan_human_default_renders_addresses_and_stats() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (_runtime, modem, cache) = start_with("human-wan", &[(WAN_XPATH, Fixture::WanIpData)])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["wan"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("status: UP"));
    assert!(stdout.contains("interface: ppp0"));
    assert!(stdout.contains("ipv4:"));
    assert!(stdout.contains("stats:"));
    assert!(stdout.contains("20.3 GiB"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_fiber_human_default_renders_optical_metrics() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/Optical/Interfaces/Interface[@uid=\"1\"]",
        Fixture::CliFiber,
    );
    modem.set_get_reply_for("Device/Optical/G988", Fixture::CliFiber);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-fiber")?;

    // Act
    let output = run_leaf_human(&cache, &url, &["fiber"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("optical:"));
    assert!(stdout.contains("rx:          -19.8 dBm"));
    assert!(stdout.contains("images:"));
    assert!(stdout.contains("ACME"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_lan_human_default_renders_pool() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/IP/Interfaces/Interface[Alias=\"IP_BR_LAN\"]/IPv4Addresses",
        Fixture::CliLan,
    );
    modem.set_get_reply_for(
        "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]",
        Fixture::CliLan,
    );
    modem.set_get_reply_for("Device/DHCPv4/Server/Enable", Fixture::CliLan);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-lan")?;

    // Act
    let output = run_leaf_human(&cache, &url, &["lan"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("ipv4:"));
    assert!(stdout.contains("dhcp server: true"));
    assert!(stdout.contains("pool:"));
    assert!(stdout.contains("LeaseTime:   1d 0h 0m 0s"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_time_human_default_renders_clock_fields() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with("human-time", &[("Device/Time", Fixture::CliTime)])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["time"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("CurrentLocalTime:"));
    assert!(stdout.contains("pool.ntp.org"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_voice_human_default_renders_lines_and_ports() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-voice",
        &[("Device/Services/VoiceServices", Fixture::CliVoice)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["voice"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("lines:"));
    assert!(stdout.contains("FXS1"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_usb_human_default_renders_interfaces_and_devices()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with("human-usb", &[("Device/USB", Fixture::CliUsb)])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["usb"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("enabled: true"));
    assert!(stdout.contains("interfaces:"));
    assert!(stdout.contains("devices:"));
    assert!(stdout.contains("1d6b"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_leds_human_default_renders_state() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/Managers/Led/LedPowerSaving", Fixture::CliLeds);
    modem.set_get_reply_for("Device/Managers/Led/LedPowerSavingMode", Fixture::CliLeds);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-leds")?;

    // Act
    let output = run_leaf_human(&cache, &url, &["leds"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout, "power_saving: false\nmode:         Auto\n");
    Ok(())
}

#[test]
fn test_cli_wifi_list_human_default_renders_table() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-wifi-list",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiList),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiList),
            ("Device/WiFi/Radios", Fixture::CliWifiList),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["wifi", "list"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("alias"));
    assert!(stdout.contains("WL_PRIV_5G"));
    assert!(stdout.contains("WPA2_PERSONAL"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_wifi_show_human_default_renders_single_row() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-wifi-show",
        &[
            ("Device/WiFi/SSIDs", Fixture::CliWifiShow),
            ("Device/WiFi/AccessPoints", Fixture::CliWifiShow),
            ("Device/WiFi/Radios", Fixture::CliWifiShow),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["wifi", "show", "PRIV1"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("WL_PRIV_5G"));
    assert!(stdout.contains("***"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_wifi_radios_human_default_renders_table() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-wifi-radios",
        &[("Device/WiFi/Radios", Fixture::CliWifiRadios)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["wifi", "radios"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("RADIO5G"));
    assert!(stdout.contains("a,ac,ax"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_wifi_clients_human_default_renders_table() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-wifi-clients",
        &[
            ("Device/WiFi/AccessPoints", Fixture::CliWifiClients),
            ("Device/Hosts/Hosts", Fixture::CliWifiClients),
            ("Device/WiFi/SSIDs", Fixture::CliWifiClients),
        ],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["wifi", "clients"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("laptop"));
    assert!(stdout.contains("802.11ax"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_show_human_default_renders_bullets()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_wifi_ap("human-wifi-mac-filter")?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["wifi", "mac-filter", "show", "PRIV1"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("mode: BLACKLIST"));
    assert!(stdout.contains("  - aa:bb:cc:00:00:01"));
    assert!(stdout.contains("  - aa:bb:cc:00:00:09"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_dhcp_leases_human_default_humanizes_lease() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for(
        "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/Clients",
        Fixture::CliDhcpLeases,
    );
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliDhcpLeases);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-dhcp-leases")?;

    // Act
    let output = run_leaf_human(&cache, &url, &["dhcp", "leases"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("laptop"));
    assert!(stdout.contains("1h 0m 0s"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_dhcp_reservations_human_default_renders_table() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-dhcp-res",
        &[(
            "Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/StaticAddresses",
            Fixture::CliDhcpReservations,
        )],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["dhcp", "reservations"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("RES_1"));
    assert!(stdout.contains("192.0.2.50"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_portfw_list_human_default_renders_table() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-portfw",
        &[(PORT_MAPPINGS_XPATH, Fixture::CliPortfwList)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["portfw", "list"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("PORTFW_RULE_1"));
    assert!(stdout.contains("ext_port"));
    assert!(stdout.contains("TCP"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_dmz_show_human_default_renders_block() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-dmz",
        &[(
            "Device/NAT/PortMappings/PortMapping[Service=\"DMZ\"]",
            Fixture::CliDmzShow,
        )],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["dmz", "show"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("enabled: true"));
    assert!(stdout.contains("192.0.2.20"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_firewall_show_human_default_renders_interfaces()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-firewall",
        &[("Device/Firewall", Fixture::CliFirewallShow)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["firewall", "show"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("port scan detection: true"));
    assert!(stdout.contains("interfaces:"));
    assert!(stdout.contains("IP_DATA"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_ddns_show_human_default_renders_clients() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-ddns",
        &[("Device/Services/DynamicDNS", Fixture::CliDdnsShow)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["ddns", "show"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("services: dyndns, noip"));
    assert!(stdout.contains("clients:"));
    assert!(stdout.contains("home.example"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_upnp_show_human_default_renders_mappings() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/UPnP/Device", Fixture::CliUpnpShow);
    modem.set_get_reply_for("Device/NAT/PortMappings", Fixture::CliUpnpShow);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-upnp")?;

    // Act
    let output = run_leaf_human(&cache, &url, &["upnp", "show"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("enabled: true"));
    assert!(stdout.contains("mappings:"));
    assert!(stdout.contains("UPNP_1"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_diag_arp_human_default_renders_table() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-arp",
        &[("Device/ARP/ArpTables", Fixture::CliDiagArp)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["diag", "arp"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("Br0"));
    assert!(stdout.contains("Reachable"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_diag_speedtest_results_human_default_renders_history()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-speedtest",
        &[(
            "Device/IP/Diagnostics/SpeedTest",
            Fixture::CliDiagSpeedtestResults,
        )],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["diag", "speedtest-results"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("Download:"));
    assert!(stdout.contains("History:"));
    assert!(stdout.contains("speedtest.example"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_describe_human_default_renders_key_value_block()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-describe",
        &[("Device/Firewall/Config", Fixture::CliDescribe)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["describe", "Device/Firewall/Config"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("xpath:      Device/Firewall/Config"));
    assert!(stdout.contains("writable:   true"));
    assert!(stdout.contains("enum:       LOW, HIGH"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_tree_human_default_renders_indented_shape() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with("human-tree", &[("Device", Fixture::CliTree)])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["tree"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("DeviceInfo: {2 keys}"));
    assert!(stdout.contains("Hosts:      [1 items]"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_commands_human_default_renders_table() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let cache = TempCacheRoot::new("human-commands")?;

    // Act
    let output = run_cli_mode(&cache, &["commands"], false)?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.starts_with("cmd"));
    assert!(stdout.contains("status"));
    assert!(stdout.contains("Return a one-shot health summary."));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_get_single_human_default_renders_raw_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliGetSingle);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-get-single")?;

    // Act
    let output = run_leaf_human(&cache, &url, &["get", "Device/DeviceInfo/UpTime"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"100\n");
    Ok(())
}

#[test]
fn test_cli_get_multi_human_default_renders_aligned_rows() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply(Fixture::CliGetMulti);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-get-multi")?;

    // Act
    let output = run_leaf_human(
        &cache,
        &url,
        &[
            "get",
            "Device/DeviceInfo/SerialNumber",
            "Device/DeviceInfo/UpTime",
        ],
    )?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("Device/DeviceInfo/SerialNumber: SER-1"));
    assert!(stdout.contains("Device/DeviceInfo/UpTime:       100"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_system_accounts_human_default_renders_lists() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-accounts",
        &[("Device/UserAccounts", Fixture::CliSystemAccounts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["system", "accounts"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("admin:"));
    assert!(stdout.contains("write:     WAN"));
    assert!(stdout.contains("read_only: LAN"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_system_logs_save_human_default_renders_saved_line()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with("human-logs-save", &[])?;
    let url = modem.url();
    let path = cache.path().join("saved.log");
    let path_text = path.to_string_lossy().into_owned();

    // Act
    let output = run_leaf_human(
        &cache,
        &url,
        &["system", "logs", "--save", path_text.as_str()],
    )?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.starts_with("saved "));
    assert!(stdout.contains(" bytes to "));
    assert!(stdout.contains(&path_text));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_host_rename_human_default_renders_ok() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with(
        "human-host-rename",
        &[(HOSTS_READ_XPATH, Fixture::CliHosts)],
    )?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["host", "rename", "1", "desk"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"ok\n");
    Ok(())
}

#[test]
fn test_cli_leds_off_human_default_renders_ok() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem, cache) = start_with("human-leds-off", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["leds", "off"])?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"ok\n");
    Ok(())
}

#[test]
fn test_cli_set_dry_run_human_default_renders_would_send() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let (_runtime, modem, cache) = start_with("human-set-dry", &[])?;
    let url = modem.url();

    // Act
    let output = run_leaf_human(&cache, &url, &["set", "Device/X", "1", "--dry-run"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("would send:"));
    assert!(stdout.contains("setValue Device/X value=1"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_status_human_color_always_flag_emits_ansi() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::CliStatus);
    modem.set_get_reply_for(WAN_XPATH, Fixture::CliStatus);
    modem.set_get_reply_for(
        "Device/Optical/Interfaces/Interface[@uid=\"1\"]",
        Fixture::CliStatus,
    );
    modem.set_get_reply_for("Device/WiFi/SSIDs", Fixture::CliStatus);
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliStatus);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-color-flag")?;

    // Act
    let output = run_leaf_human(&cache, &url, &["--color", "always", "status"])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains('\u{1b}'));
    assert!(stdout.contains("\x1b[92mUP\x1b[0m"));
    Ok(())
}

/// Write one configuration whose color mode is always.
fn write_always_color_config(root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut config = Config::default();
    "192.0.2.1".clone_into(&mut config.modem.host);
    "admin".clone_into(&mut config.modem.user);
    config.modem.password = HiddenString::from(TEST_PASSWORD);
    config.control.socket_path = root.join("daemon.sock").to_string_lossy().into_owned();
    config.output.color = sagemcom_config::ColorMode::Always;
    let directory = root.join("sagemcom");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(template::FILE_NAME);
    sagemcom_config::save::write_atomic(&path, template::render(&config).as_bytes())?;
    Ok(())
}

#[test]
fn test_cli_status_human_config_always_emits_ansi() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, mut modem) = start_modem()?;
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::CliStatus);
    modem.set_get_reply_for(WAN_XPATH, Fixture::CliStatus);
    modem.set_get_reply_for(
        "Device/Optical/Interfaces/Interface[@uid=\"1\"]",
        Fixture::CliStatus,
    );
    modem.set_get_reply_for("Device/WiFi/SSIDs", Fixture::CliStatus);
    modem.set_get_reply_for("Device/Hosts/Hosts", Fixture::CliStatus);
    let url = modem.url();
    let cache = TempCacheRoot::new("human-color-config")?;
    let config_home = cache.path().join("config-home");
    write_always_color_config(&config_home)?;
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .env("HOME", cache.path())
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_CACHE_HOME", cache.path())
        .args(leaf_args(url.as_str(), &["status"]));

    // Act
    let output = command.output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("\x1b[92mUP\x1b[0m"));
    Ok(())
}

#[test]
fn test_cli_batch_human_default_renders_compact_json() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("human-batch-default")?;
    let path = batch_file(&cache, "batch.json", BATCH_MIXED)?;

    // Act
    let output = run_leaf_human(&cache, &url, &["batch", path_arg(&path)?])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.starts_with('['));
    assert!(stdout.contains("\"method\":\"setValue\""));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_batch_explicit_human_output_renders_generic_view()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let (_runtime, modem) = start_modem()?;
    let url = modem.url();
    let cache = TempCacheRoot::new("human-batch-explicit")?;
    let path = batch_file(&cache, "batch.json", BATCH_MIXED)?;

    // Act
    let output = run_leaf_human(&cache, &url, &["-o", "human", "batch", path_arg(&path)?])?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(!stdout.starts_with('['));
    assert!(stdout.contains("method"));
    assert!(stdout.contains("setValue"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}
