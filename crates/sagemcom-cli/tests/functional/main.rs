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

/// Run one read leaf against one fake modem.
fn run_leaf(
    cache: &TempCacheRoot,
    url: &str,
    args: &[&str],
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    let mut command = vec![
        "--host",
        url,
        "--user",
        "admin",
        "--password",
        TEST_PASSWORD,
    ];
    command.extend_from_slice(args);
    run_cli(cache, &command)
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
    r#""relay":{"Enable":false,"Status":"Disabled","ForwardedQueries":0}}"#,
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
