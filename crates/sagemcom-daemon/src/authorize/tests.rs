// SPDX-License-Identifier: MIT

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Parser;
use tempfile::TempDir;

use super::{
    AuthorizeError, AuthorizeInputs, AuthorizeOutcome, Grant, GrantOutcome, ProbeTarget,
    RetryPolicy, await_grant, grant_is_fresh, read_marker, run_with, subcommand, subcommand_with,
    unix_now, write_marker,
};
use crate::cli::{Cli, ExitStatus, RunContext};
use sagemcom_config::grant::{BUNDLE_ID, BundleIdentity, data_directory};
use sagemcom_config::paths::Platform;
use sagemcom_config::{Config, HiddenString, template};

/// Return no environment value.
fn no_env(_key: &str) -> Option<String> {
    None
}

/// Return a path as owned text for an environment table.
fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Return one command as owned arguments.
fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|value| (*value).to_owned()).collect()
}

/// Return `path` relative to the absolute directory `base` through `..`.
fn relative_to(base: &Path, path: &Path) -> PathBuf {
    let tail = path.strip_prefix("/").unwrap_or(path);
    let mut relative = PathBuf::new();
    for component in base.components() {
        if matches!(component, std::path::Component::Normal(_)) {
            relative.push("..");
        }
    }
    relative.push(tail);
    relative
}

/// Build the hidden-flag arguments for one configuration file.
fn authorize_cli(config: &Path) -> Cli {
    Cli::try_parse_from([
        "sagemcom-daemon",
        "--authorize-local-network",
        "--config",
        config.to_str().expect("the temporary path is UTF-8"),
    ])
    .expect("the authorize arguments parse")
}

/// Write one private configuration from a complete document.
fn write_document(root: &Path, config: &Config) -> Result<PathBuf, Box<dyn Error>> {
    let path = root.join("config.toml");
    fs::write(&path, template::render(config))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

/// Write a valid configuration that points its socket at `<root>/data`.
fn write_config(root: &Path, host: &str, timeout_secs: i64) -> Result<PathBuf, Box<dyn Error>> {
    let mut config = Config::default();
    host.clone_into(&mut config.modem.host);
    config.modem.user = "admin".to_owned();
    config.modem.password = HiddenString::from("hunter2");
    config.daemon.probe_timeout_secs = timeout_secs;
    config.control.socket_path = root.join("data/daemon.sock").to_string_lossy().into_owned();
    write_document(root, &config)
}

/// Write a valid configuration with an explicit socket path.
fn write_config_with_socket(root: &Path, socket: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let mut config = Config::default();
    config.modem.host = "modem.invalid".to_owned();
    config.modem.user = "admin".to_owned();
    config.modem.password = HiddenString::from("hunter2");
    config.control.socket_path = socket.to_string_lossy().into_owned();
    write_document(root, &config)
}

/// Return the fixture bundle identity that the hidden mode records.
fn bundle() -> BundleIdentity {
    BundleIdentity {
        id: BUNDLE_ID.to_owned(),
        path: PathBuf::from("/opt/sagemcom/libexec/sagemcom/sagemcom-daemon.app"),
    }
}

/// Return one v1 grant record for a bundle path and a timestamp.
fn record_text(bundle: &Path, epoch_secs: i64) -> String {
    format!("v1 {epoch_secs} {BUNDLE_ID} {}\n", path_string(bundle))
}

/// Build a grant seam with a fixed clock and a no-op sleep.
fn grant<'a>(
    policy: RetryPolicy,
    probe: &'a dyn Fn(&str, u16, Duration) -> bool,
    now: &'a dyn Fn() -> i64,
) -> Grant<'a> {
    Grant {
        policy,
        probe,
        sleep: &|_| {},
        now,
        elapsed: &|| Duration::ZERO,
        bundle: Some(bundle()),
    }
}

/// Run the hidden authorize mode with an explicit grant seam.
fn run_grant(
    cli: &Cli,
    env: &dyn Fn(&str) -> Option<String>,
    grant: &Grant<'_>,
) -> Result<(ExitStatus, String, String), Box<dyn Error>> {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let status = {
        let mut context = RunContext {
            env,
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        run_with(cli, &mut context, grant)?
    };
    Ok((
        status,
        String::from_utf8(stdout)?,
        String::from_utf8(stderr)?,
    ))
}

/// Build a bundle environment override under `Contents/MacOS`.
fn bundle_env(bundle: &Path) -> impl Fn(&str) -> Option<String> {
    let binary = bundle.join("Contents/MacOS/sagemcom-daemon");
    let text = path_string(&binary);
    move |key: &str| (key == "SAGEMCOM_DAEMON_BINARY").then(|| text.clone())
}

#[test]
fn test_authorize_run_with_success_writes_the_marker() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let config = write_config(dir.path(), "modem.invalid", 5)?;
    let cli = authorize_cli(&config);
    let probe = |host: &str, port: u16, timeout: Duration| {
        (host, port, timeout) == ("modem.invalid", 80, Duration::from_secs(5))
    };
    let grant = grant(
        RetryPolicy {
            interval: Duration::from_secs(2),
            budget: Duration::from_secs(90),
        },
        &probe,
        &|| 4_242,
    );

    // Act
    let (status, stdout, stderr) = run_grant(&cli, &no_env, &grant)?;

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(stdout, "local network access granted\n");
    assert_eq!(stderr, "");
    let data = dir.path().join("data");
    let marker = data.join("local-network-grant");
    assert_eq!(
        fs::read_to_string(&marker)?,
        format!("v1 4242 {BUNDLE_ID} {}\n", path_string(&bundle().path))
    );
    assert_eq!(fs::metadata(&marker)?.permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(&data)?.permissions().mode() & 0o777, 0o700);
    Ok(())
}

#[test]
fn test_authorize_run_with_timeout_returns_network_status() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let config = write_config(dir.path(), "modem.invalid", 5)?;
    let cli = authorize_cli(&config);
    let calls = Cell::new(0_u32);
    let probe = |_host: &str, _port: u16, _timeout: Duration| {
        calls.set(calls.get().saturating_add(1));
        false
    };
    let clock = Cell::new(Duration::ZERO);
    let sleep = |step: Duration| clock.set(clock.get().saturating_add(step));
    let elapsed = || clock.get();
    let grant = Grant {
        policy: RetryPolicy {
            interval: Duration::from_secs(1),
            budget: Duration::from_secs(3),
        },
        probe: &probe,
        sleep: &sleep,
        now: &|| 4_242,
        elapsed: &elapsed,
        bundle: Some(bundle()),
    };

    // Act
    let (status, stdout, stderr) = run_grant(&cli, &no_env, &grant)?;

    // Assert
    assert_eq!(status, ExitStatus::Network);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "error: the modem did not answer; approve the Local Network prompt for sagemcom-daemon\n"
    );
    assert_eq!(calls.get(), 4);
    assert!(!dir.path().join("data/local-network-grant").exists());
    Ok(())
}

#[test]
fn test_authorize_run_without_a_config_path_returns_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let cli = Cli::try_parse_from(["sagemcom-daemon", "--authorize-local-network"])?;
    let grant = grant(RetryPolicy::default(), &|_, _, _| true, &|| 1);

    // Act
    let (status, stdout, stderr) = run_grant(&cli, &no_env, &grant)?;

    // Assert
    assert_eq!(status, ExitStatus::Config);
    assert_eq!(stdout, "");
    assert!(
        stderr.starts_with("error: cannot resolve"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("--config"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_authorize_run_with_an_invalid_config_returns_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let config = write_config(dir.path(), "", 5)?;
    let cli = authorize_cli(&config);
    let grant = grant(RetryPolicy::default(), &|_, _, _| true, &|| 1);

    // Act
    let (status, stdout, stderr) = run_grant(&cli, &no_env, &grant)?;

    // Assert
    assert_eq!(status, ExitStatus::Config);
    assert_eq!(stdout, "");
    assert!(stderr.contains("modem.host"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_authorize_run_with_an_unparseable_config_returns_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let config = dir.path().join("config.toml");
    fs::write(&config, "not = [toml")?;
    fs::set_permissions(&config, fs::Permissions::from_mode(0o600))?;
    let cli = authorize_cli(&config);
    let grant = grant(RetryPolicy::default(), &|_, _, _| true, &|| 1);

    // Act
    let (status, stdout, stderr) = run_grant(&cli, &no_env, &grant)?;

    // Assert
    assert_eq!(status, ExitStatus::Config);
    assert_eq!(stdout, "");
    assert!(stderr.contains("invalid TOML"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_authorize_run_with_an_unwritable_data_dir_returns_failure() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let locked = root.join("locked");
    fs::create_dir(&locked)?;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500))?;
    let config = write_config_with_socket(&root, &locked.join("data/daemon.sock"))?;
    let cli = authorize_cli(&config);
    let grant = grant(RetryPolicy::default(), &|_, _, _| true, &|| 1);

    // Act
    let (status, _, stderr) = run_grant(&cli, &no_env, &grant)?;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700))?;

    // Assert
    assert_eq!(status, ExitStatus::Failure);
    assert!(
        stderr.starts_with("error: cannot create "),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_authorize_run_with_a_read_only_data_dir_returns_failure() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let data = root.join("data");
    fs::create_dir(&data)?;
    fs::set_permissions(&data, fs::Permissions::from_mode(0o500))?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let cli = authorize_cli(&config);
    let grant = grant(RetryPolicy::default(), &|_, _, _| true, &|| 1);

    // Act
    let (status, _, stderr) = run_grant(&cli, &no_env, &grant)?;
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;

    // Assert
    assert_eq!(status, ExitStatus::Failure);
    assert!(
        stderr.starts_with("error: cannot write "),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_authorize_write_marker_reports_a_read_only_directory() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let data = dir.path().join("data");
    fs::create_dir(&data)?;
    fs::set_permissions(&data, fs::Permissions::from_mode(0o500))?;

    // Act
    let result = write_marker(&data, 1, &bundle());
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;

    // Assert
    assert!(matches!(result, Err(AuthorizeError::Write { .. })));
    Ok(())
}

#[test]
fn test_authorize_await_grant_with_zero_budget_probes_once() {
    // Arrange
    let calls = Cell::new(0_u32);
    let probe = |_host: &str, _port: u16, _timeout: Duration| {
        calls.set(calls.get().saturating_add(1));
        false
    };
    let grant = grant(
        RetryPolicy {
            interval: Duration::from_secs(2),
            budget: Duration::ZERO,
        },
        &probe,
        &|| 0,
    );
    let target = ProbeTarget {
        host: "modem.invalid",
        port: 80,
        timeout: Duration::from_secs(1),
    };

    // Act
    let outcome = await_grant(&target, &grant);

    // Assert
    assert_eq!(outcome, GrantOutcome::TimedOut);
    assert_eq!(calls.get(), 1);
}

#[test]
fn test_authorize_await_grant_with_zero_interval_stops() {
    // Arrange
    let calls = Cell::new(0_u32);
    let probe = |_host: &str, _port: u16, _timeout: Duration| {
        calls.set(calls.get().saturating_add(1));
        false
    };
    let grant = grant(
        RetryPolicy {
            interval: Duration::ZERO,
            budget: Duration::from_secs(3),
        },
        &probe,
        &|| 0,
    );
    let target = ProbeTarget {
        host: "modem.invalid",
        port: 80,
        timeout: Duration::from_secs(1),
    };

    // Act
    let outcome = await_grant(&target, &grant);

    // Assert
    assert_eq!(outcome, GrantOutcome::TimedOut);
    assert_eq!(calls.get(), 1);
}

#[test]
fn test_authorize_await_grant_returns_on_the_first_success() {
    // Arrange
    let calls = Cell::new(0_u32);
    let probe = |_host: &str, _port: u16, _timeout: Duration| {
        calls.set(calls.get().saturating_add(1));
        calls.get() == 2
    };
    let grant = grant(
        RetryPolicy {
            interval: Duration::from_secs(1),
            budget: Duration::from_secs(5),
        },
        &probe,
        &|| 0,
    );
    let target = ProbeTarget {
        host: "modem.invalid",
        port: 80,
        timeout: Duration::from_secs(1),
    };

    // Act
    let outcome = await_grant(&target, &grant);

    // Assert
    assert_eq!(outcome, GrantOutcome::Granted);
    assert_eq!(calls.get(), 2);
}

#[test]
fn test_authorize_await_grant_counts_probe_time_in_the_budget() {
    // Arrange — every probe takes two seconds and the budget is five seconds.
    let clock = Cell::new(Duration::ZERO);
    let calls = Cell::new(0_u32);
    let probe = |_host: &str, _port: u16, _timeout: Duration| {
        calls.set(calls.get().saturating_add(1));
        clock.set(clock.get().saturating_add(Duration::from_secs(2)));
        false
    };
    let sleep = |step: Duration| clock.set(clock.get().saturating_add(step));
    let elapsed = || clock.get();
    let grant = Grant {
        policy: RetryPolicy {
            interval: Duration::from_secs(2),
            budget: Duration::from_secs(5),
        },
        probe: &probe,
        sleep: &sleep,
        now: &|| 0,
        elapsed: &elapsed,
        bundle: Some(bundle()),
    };
    let target = ProbeTarget {
        host: "modem.invalid",
        port: 80,
        timeout: Duration::from_secs(5),
    };

    // Act
    let outcome = await_grant(&target, &grant);

    // Assert — two probes (four seconds) plus one two-second sleep reach six
    // seconds; the loop stops before a fourth probe.
    assert_eq!(outcome, GrantOutcome::TimedOut);
    assert_eq!(calls.get(), 2);
    assert_eq!(clock.get(), Duration::from_secs(6));
}

#[test]
fn test_authorize_grant_is_fresh_accepts_the_boundary() {
    // Act
    let fresh = grant_is_fresh(880, 1_000);

    // Assert
    assert!(fresh);
}

#[test]
fn test_authorize_grant_is_fresh_rejects_an_old_marker() {
    // Act
    let fresh = grant_is_fresh(879, 1_000);

    // Assert
    assert!(!fresh);
}

#[test]
fn test_authorize_grant_is_fresh_rejects_the_widest_old_marker() {
    // Act — the age cannot be represented, so the marker cannot be fresh.
    let fresh = grant_is_fresh(i64::MIN, i64::MAX);

    // Assert
    assert!(!fresh);
}

#[test]
fn test_authorize_grant_is_fresh_rejects_a_future_marker() {
    // Act
    let fresh = grant_is_fresh(1_001, 1_000);

    // Assert
    assert!(!fresh);
}

#[test]
fn test_authorize_read_marker_without_a_file_is_none() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let marker = read_marker(dir.path());

    // Assert
    assert_eq!(marker, None);
    Ok(())
}

#[test]
fn test_authorize_read_marker_with_a_malformed_file_is_none() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    fs::write(dir.path().join("local-network-grant"), "not-a-number\n")?;

    // Act
    let marker = read_marker(dir.path());

    // Assert
    assert_eq!(marker, None);
    Ok(())
}

#[test]
fn test_authorize_read_marker_with_a_v1_record_reads_the_timestamp() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    fs::write(
        dir.path().join("local-network-grant"),
        record_text(Path::new("/opt/sagemcom-daemon.app"), 4_242),
    )?;

    // Act
    let marker = read_marker(dir.path());

    // Assert
    assert_eq!(marker, Some(4_242));
    Ok(())
}

#[test]
fn test_authorize_unix_now_is_positive() {
    // Act
    let now = unix_now();

    // Assert
    assert!(now > 0);
}

#[test]
fn test_authorize_data_directory_is_the_socket_parent() {
    // Act
    let data = data_directory(Path::new("/tmp/sagemcom/daemon.sock"));

    // Assert
    assert_eq!(data, PathBuf::from("/tmp/sagemcom"));
}

#[test]
fn test_authorize_data_directory_without_a_parent_is_the_current_dir() {
    // Act
    let data = data_directory(Path::new("daemon.sock"));

    // Assert
    assert_eq!(data, PathBuf::from("."));
}

#[test]
fn test_authorize_subcommand_on_linux_is_not_required() {
    // Arrange
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(owned(args));
        Ok(())
    };
    let inputs = AuthorizeInputs {
        exe: Path::new("/bin/sagemcom-daemon"),
        config: None,
        env: &no_env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::Linux, &inputs);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::NotRequired));
    assert!(calls.borrow().is_empty());
}

#[test]
fn test_authorize_subcommand_without_a_bundle_reports_no_bundle() {
    // Arrange
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(owned(args));
        Ok(())
    };
    let inputs = AuthorizeInputs {
        exe: Path::new("/tmp/bin/sagemcom-daemon"),
        config: None,
        env: &no_env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::MacOs, &inputs);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::NoBundle));
    assert!(calls.borrow().is_empty());
}

#[test]
fn test_authorize_subcommand_open_argv_is_exact() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let data = root.join("data");
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| -> io::Result<()> {
        calls.borrow_mut().push(owned(args));
        fs::create_dir_all(&data)?;
        fs::write(
            data.join("local-network-grant"),
            record_text(&bundle, unix_now()),
        )?;
        Ok(())
    };
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::MacOs, &inputs);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::Granted));
    assert_eq!(
        calls.borrow().clone(),
        vec![vec![
            "open".to_owned(),
            "-n".to_owned(),
            "-W".to_owned(),
            path_string(&bundle),
            "--args".to_owned(),
            "--authorize-local-network".to_owned(),
            "--config".to_owned(),
            path_string(&config),
        ]]
    );
    Ok(())
}

#[test]
fn test_authorize_subcommand_with_a_stale_marker_is_denied() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let data = root.join("data");
    fs::create_dir_all(&data)?;
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
    fs::write(data.join("local-network-grant"), record_text(&bundle, 0))?;
    let run = |_args: &[&str]| Ok(());
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::MacOs, &inputs);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::Denied));
    Ok(())
}

#[test]
fn test_authorize_subcommand_without_a_marker_is_denied() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let run = |_args: &[&str]| Ok(());
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::MacOs, &inputs);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::Denied));
    Ok(())
}

#[test]
fn test_authorize_subcommand_open_failure_is_a_launch_failure() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let run = |_args: &[&str]| Err(io::Error::other("open failed"));
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::MacOs, &inputs);

    // Assert
    assert_eq!(
        outcome,
        Ok(AuthorizeOutcome::LaunchFailed {
            message: "open failed".to_owned()
        })
    );
    Ok(())
}

#[test]
fn test_authorize_subcommand_with_a_marker_seeded_before_the_launch_is_denied()
-> Result<(), Box<dyn Error>> {
    // Arrange — a marker one second older than the launch instant.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let data = root.join("data");
    fs::create_dir_all(&data)?;
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
    fs::write(data.join("local-network-grant"), record_text(&bundle, 999))?;
    let run = |_args: &[&str]| Ok(());
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand_with(Platform::MacOs, &inputs, &|| 1_000);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::Denied));
    Ok(())
}

#[test]
fn test_authorize_subcommand_with_a_fresh_seeded_marker_and_a_noop_launcher_is_denied()
-> Result<(), Box<dyn Error>> {
    // Arrange — a fresh marker that only the launch cleanup can remove.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let data = root.join("data");
    fs::create_dir_all(&data)?;
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
    fs::write(data.join("local-network-grant"), record_text(&bundle, 1000))?;
    let run = |_args: &[&str]| Ok(());
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand_with(Platform::MacOs, &inputs, &|| 1_000);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::Denied));
    assert!(!data.join("local-network-grant").exists());
    Ok(())
}

#[test]
fn test_authorize_subcommand_with_a_marker_older_than_the_launch_is_denied()
-> Result<(), Box<dyn Error>> {
    // Arrange — the launcher writes a marker from before the launch instant.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let data = root.join("data");
    let run = |_args: &[&str]| -> io::Result<()> {
        fs::create_dir_all(&data)?;
        fs::write(data.join("local-network-grant"), record_text(&bundle, 999))?;
        Ok(())
    };
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand_with(Platform::MacOs, &inputs, &|| 1_000);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::Denied));
    Ok(())
}

#[test]
fn test_authorize_subcommand_with_a_future_marker_is_denied() -> Result<(), Box<dyn Error>> {
    // Arrange — the launcher writes a marker stamped after the clock.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let data = root.join("data");
    let run = |_args: &[&str]| -> io::Result<()> {
        fs::create_dir_all(&data)?;
        fs::write(data.join("local-network-grant"), record_text(&bundle, 1001))?;
        Ok(())
    };
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand_with(Platform::MacOs, &inputs, &|| 1_000);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::Denied));
    Ok(())
}

#[test]
fn test_authorize_subcommand_with_an_unremovable_marker_is_a_remove_error()
-> Result<(), Box<dyn Error>> {
    // Arrange — a data directory that refuses the marker removal.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let data = root.join("data");
    fs::create_dir_all(&data)?;
    fs::write(data.join("local-network-grant"), record_text(&bundle, 1000))?;
    fs::set_permissions(&data, fs::Permissions::from_mode(0o500))?;
    let run = |_args: &[&str]| Ok(());
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand_with(Platform::MacOs, &inputs, &|| 1_000);
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;

    // Assert
    let error = outcome.expect_err("the marker cannot be removed");
    assert_eq!(error.status(), ExitStatus::Failure);
    assert!(matches!(error, AuthorizeError::Remove { .. }));
    Ok(())
}

#[test]
fn test_authorize_subcommand_forwards_an_absolute_config_path() -> Result<(), Box<dyn Error>> {
    // Arrange — a relative `--config` that only resolves from the working directory.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let relative = relative_to(&std::env::current_dir()?, &config);
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let data = root.join("data");
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| -> io::Result<()> {
        calls.borrow_mut().push(owned(args));
        fs::create_dir_all(&data)?;
        fs::write(data.join("local-network-grant"), record_text(&bundle, 1000))?;
        Ok(())
    };
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&relative),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand_with(Platform::MacOs, &inputs, &|| 1_000);

    // Assert — the app bundle receives the absolute path, not the relative one.
    let absolute = std::env::current_dir()?.join(&relative);
    assert_eq!(outcome, Ok(AuthorizeOutcome::Granted));
    assert_eq!(
        calls.borrow().clone(),
        vec![vec![
            "open".to_owned(),
            "-n".to_owned(),
            "-W".to_owned(),
            path_string(&bundle),
            "--args".to_owned(),
            "--authorize-local-network".to_owned(),
            "--config".to_owned(),
            path_string(&absolute),
        ]]
    );
    Ok(())
}

#[test]
fn test_authorize_subcommand_without_a_config_path_is_a_config_error() {
    // Arrange
    let env = |key: &str| match key {
        "SAGEMCOM_DAEMON_BINARY" => Some("/opt/My.app/Contents/MacOS/sagemcom-daemon".to_owned()),
        _ => None,
    };
    let run = |_args: &[&str]| Ok(());
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: None,
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::MacOs, &inputs);

    // Assert
    let error = outcome.expect_err("the config path is absent");
    assert_eq!(error.status(), ExitStatus::Config);
    assert!(matches!(error, AuthorizeError::Config { .. }));
}

#[test]
fn test_authorize_subcommand_with_an_invalid_config_is_an_error() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = write_config(&root, "", 5)?;
    let bundle = root.join("My.app");
    let run = |_args: &[&str]| Ok(());
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::MacOs, &inputs);

    // Assert
    let error = outcome.expect_err("the config is invalid");
    assert_eq!(error.status(), ExitStatus::Config);
    assert!(matches!(error, AuthorizeError::Config { .. }));
    Ok(())
}

#[test]
fn test_authorize_subcommand_with_an_unparseable_config_is_an_error() -> Result<(), Box<dyn Error>>
{
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let config = root.join("config.toml");
    fs::write(&config, "not = [toml")?;
    fs::set_permissions(&config, fs::Permissions::from_mode(0o600))?;
    let bundle = root.join("My.app");
    let run = |_args: &[&str]| Ok(());
    let env = bundle_env(&bundle);
    let inputs = AuthorizeInputs {
        exe: Path::new("/opt/bin/sagemcom-daemon"),
        config: Some(&config),
        env: &env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::MacOs, &inputs);

    // Assert
    let error = outcome.expect_err("the config is unparseable");
    assert_eq!(error.status(), ExitStatus::Config);
    assert!(matches!(error, AuthorizeError::Config { .. }));
    Ok(())
}

#[test]
fn test_authorize_subcommand_resolves_the_bundle_beside_the_exe() -> Result<(), Box<dyn Error>> {
    // Arrange — a real bundle beside the running binary, no env override.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let exe = root.join("bin/sagemcom-daemon");
    fs::create_dir_all(exe.parent().expect("the exe has a parent"))?;
    fs::write(&exe, "")?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let binary = bundle.join("Contents/MacOS/sagemcom-daemon");
    fs::create_dir_all(binary.parent().expect("the bundle has a parent"))?;
    fs::write(&binary, "")?;
    let config = write_config(&root, "modem.invalid", 5)?;
    let data = root.join("data");
    let run = |_args: &[&str]| -> io::Result<()> {
        fs::create_dir_all(&data)?;
        fs::write(
            data.join("local-network-grant"),
            record_text(&bundle, unix_now()),
        )?;
        Ok(())
    };
    let inputs = AuthorizeInputs {
        exe: &exe,
        config: Some(&config),
        env: &no_env,
        run: &run,
    };

    // Act
    let outcome = subcommand(Platform::MacOs, &inputs);

    // Assert
    assert_eq!(outcome, Ok(AuthorizeOutcome::Granted));
    Ok(())
}
