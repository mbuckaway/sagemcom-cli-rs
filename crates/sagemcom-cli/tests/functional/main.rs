// SPDX-License-Identifier: MIT

//! Check the help, usage and error paths of the built `sagemcom` binary.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use assert_cmd::Command;

#[path = "../support/mod.rs"]
#[expect(
    dead_code,
    unreachable_pub,
    reason = "the functional tests use part of the shared fake modem surface"
)]
mod support;

use support::{FakeModem, Fixture};

/// Set the ten group subcommands that the root registers.
const GROUP_NAMES: [&str; 10] = [
    "host", "wifi", "dhcp", "portfw", "dmz", "upnp", "firewall", "ddns", "diag", "system",
];

/// Set the output flags that the root registers.
const OUTPUT_FLAGS: [&str; 9] = [
    "--output",
    "--fields",
    "--where",
    "--limit",
    "--show-secrets",
    "--dry-run",
    "--yes",
    "--timeout",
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

/// Return the group names whose `--help` exits zero.
fn groups_with_help_exit_zero() -> Result<Vec<&'static str>, Box<dyn std::error::Error>> {
    let mut passed = Vec::new();
    for group in GROUP_NAMES {
        let output = Command::cargo_bin("sagemcom")?
            .args([group, "--help"])
            .output()?;
        if output.status.code() == Some(0) {
            passed.push(group);
        }
    }
    Ok(passed)
}

/// Return the exit code for one `--timeout` value.
fn timeout_exit_code(timeout: &str) -> Result<Option<i32>, Box<dyn std::error::Error>> {
    let output = Command::cargo_bin("sagemcom")?
        .args(["--timeout", timeout, "get", "Device/X"])
        .output()?;
    Ok(output.status.code())
}

#[test]
fn test_cli_root_help_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.arg("--help").output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_cli_root_help_lists_global_flags() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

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
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.args(["get", "--help"]).output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_cli_get_help_shows_the_xpath_argument() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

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
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.args(["--bogus"]).output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    Ok(())
}

#[test]
fn test_cli_refused_connection_exits_five() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;
    command.args([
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
    let mut command = Command::cargo_bin("sagemcom")?;
    command.args([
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

/// Set the stderr envelope that a run without any password must print
/// (`cli.py:115-117`).
const NO_PASSWORD_STDERR: &str = concat!(
    r#"{"error":{"type":"auth","message":"no password: set "#,
    r#"SALTROUTER_PASSWORD (or SALTROUTER_PW), a .env file, or --password"}}"#,
    "\n"
);

#[test]
fn test_cli_missing_password_exits_three() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let modem = runtime.block_on(FakeModem::start())?;
    let url = modem.url();
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .args([
            "--host",
            url.as_str(),
            "get",
            "Device/DeviceInfo/SerialNumber",
        ])
        .env_remove("SAGEMCOM_PASSWORD")
        .env_remove("SAGEMCOM_PW")
        .env_remove("SALTROUTER_PASSWORD")
        .env_remove("SALTROUTER_PW");

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_eq!(output.stderr.as_slice(), NO_PASSWORD_STDERR.as_bytes());
    assert!(output.stderr.is_ascii());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("auth")
    );
    let message = envelope
        .pointer("/error/message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    assert!(message.contains("no password"));
    assert!(!message.contains("SAGEMCOM_PASSWORD="));
    assert!(!message.contains("--password="));
    Ok(())
}

#[test]
fn test_cli_root_help_lists_ten_groups() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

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
    let mut command = Command::cargo_bin("sagemcom")?;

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
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command
        .args(["get", "Device/X", "--output", "json", "--help"])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_cli_timeout_rejects_zero_and_negative() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let [zero, negative] = ["0", "-1"];

    // Act
    let codes = [timeout_exit_code(zero)?, timeout_exit_code(negative)?];

    // Assert
    assert_eq!(codes, [Some(2), Some(2)]);
    Ok(())
}

#[test]
fn test_cli_get_output_json_compact() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: the default format is compact JSON plus one trailing newline.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();
    let mut command = Command::cargo_bin("sagemcom")?;
    command.args([
        "--host",
        url.as_str(),
        "--password",
        "fixture-input", // ggignore — non-secret test fixture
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
fn test_cli_get_output_jsonl() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: a non-list value is one compact JSON row.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();
    let mut command = Command::cargo_bin("sagemcom")?;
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
        let mut command = Command::cargo_bin("sagemcom")?;
        command
            .args([
                "--host",
                url.as_str(),
                "--password",
                "fixture-input", // ggignore — non-secret test fixture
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
    let mut command = Command::cargo_bin("sagemcom")?;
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

/// Run the built binary with one XDG cache root and the given arguments.
fn run_cli(
    cache: &TempCacheRoot,
    args: &[&str],
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    let mut command = Command::cargo_bin("sagemcom")?;
    command.env("XDG_CACHE_HOME", cache.path()).args(args);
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

/// Count the recorded requests that carry one method.
fn count_method(recorded: &[support::RecordedRequest], method: &str) -> usize {
    recorded
        .iter()
        .filter(|request| request.method == method)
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
