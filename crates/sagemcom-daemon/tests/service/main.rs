// SPDX-License-Identifier: MIT

//! Functional tests for `install` and `uninstall`.
//!
//! Every test runs the built binary with a temporary `HOME`, `XDG_CONFIG_HOME`
//! and `SAGEMCOM_DATA_DIR`. The `PATH` points at a fake service manager that
//! records its calls in a marker file, so no test runs `launchctl`, runs
//! `systemctl`, or starts a service.

use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use tempfile::TempDir;

/// Return the repository packaging directory that holds both templates.
fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging")
}

/// Build one daemon command that reads no real user configuration.
fn command(home: &Path, data: &Path, path_dir: &Path) -> Result<Command, Box<dyn Error>> {
    let mut command = Command::cargo_bin("sagemcom-daemon")?;
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("xdg"))
        .env("SAGEMCOM_DATA_DIR", data)
        .env("PATH", path_dir)
        .env_remove("SAGEMCOM_PASSWORD")
        .env_remove("SAGEMCOM_PW");
    Ok(command)
}

/// Write a fake `launchctl` and `systemctl` that record each call and exit zero.
///
/// The fake `launchctl` prints a property list for `print`, exactly as the real
/// one does, so a probe whose stdout leaks into `start` is caught. A
/// `print-fails` marker in the same directory makes `print` exit non-zero, so a
/// test can exercise the `bootstrap` path for a label that is not loaded.
fn fake_service_manager(directory: &Path) -> Result<(), Box<dyn Error>> {
    let marker = directory.join("calls");
    let print_fails = directory.join("print-fails");
    let record = format!("printf '%s\\n' \"$0 $*\" >> '{}'\n", marker.display());
    let launchctl = format!(
        "#!/bin/sh\n{record}\
         if [ \"$1\" = print ]; then\n\
           if [ -f '{fails}' ]; then printf 'service not loaded\\n' >&2; exit 1; fi\n\
           printf 'launchctl property list\\n'\n\
         fi\n\
         exit 0\n",
        fails = print_fails.display()
    );
    let systemctl = format!("#!/bin/sh\n{record}exit 0\n");
    for (name, body) in [("launchctl", launchctl), ("systemctl", systemctl)] {
        let path = directory.join(name);
        fs::write(&path, body)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Return the marker file that the fake service manager appends to.
fn calls(bin: &Path) -> PathBuf {
    bin.join("calls")
}

/// Return the service file that `install` writes on this platform.
#[cfg(target_os = "macos")]
fn target(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist")
}

/// Return the service file that `install` writes on this platform.
#[cfg(not(target_os = "macos"))]
fn target(home: &Path) -> PathBuf {
    home.join("xdg/systemd/user/sagemcom-daemon.service")
}

/// Return the enable command that `install` prints on this platform.
#[cfg(target_os = "macos")]
fn enable_fragment() -> &'static str {
    "launchctl bootstrap gui/"
}

/// Return the enable command that `install` prints on this platform.
#[cfg(not(target_os = "macos"))]
fn enable_fragment() -> &'static str {
    "systemctl --user daemon-reload && systemctl --user enable --now sagemcom-daemon"
}

/// Return the template name that this platform expects.
#[cfg(target_os = "macos")]
fn template_name() -> &'static str {
    "ca.buckaway.sagemcom-daemon.plist.in"
}

/// Return the template name that this platform expects.
#[cfg(not(target_os = "macos"))]
fn template_name() -> &'static str {
    "sagemcom-daemon.service.in"
}

/// Assert the rendered plist keys from `CI-AND-RELEASE.md` §7.2.
#[cfg(target_os = "macos")]
fn assert_keys(body: &str, home: &Path) {
    let config = home.join("xdg/sagemcom/daemon.toml");
    assert!(body.contains("<key>Label</key>"));
    assert!(body.contains("<key>ProgramArguments</key>"));
    assert!(body.contains(config.to_string_lossy().as_ref()));
    assert!(body.contains("<key>RunAtLoad</key>"));
    assert!(body.contains("<key>KeepAlive</key>"));
    assert!(body.contains("<key>Umask</key>"));
    assert!(body.contains("<integer>63</integer>"));
    assert!(!body.contains("<key>StandardOutPath</key>"));
    assert!(body.contains("<key>StandardErrorPath</key>"));
}

/// Assert the rendered unit keys from `CI-AND-RELEASE.md` §7.3.
#[cfg(not(target_os = "macos"))]
fn assert_keys(body: &str, home: &Path) {
    let config = home.join("xdg/sagemcom/daemon.toml");
    assert!(body.contains("Description=sagemcom modem connectivity monitor"));
    assert!(body.contains("After=network-online.target"));
    assert!(body.contains("Wants=network-online.target"));
    assert!(body.contains("Type=simple"));
    assert!(body.contains(config.to_string_lossy().as_ref()));
    assert!(body.contains("Restart=on-failure"));
    assert!(body.contains("RestartSec=10"));
    assert!(body.contains("TimeoutStopSec=10"));
    assert!(body.contains("UMask=0077"));
    assert!(body.contains("WantedBy=default.target"));
}

/// Assert the plist carries the resolved binary and the `--config` flag.
#[cfg(target_os = "macos")]
fn assert_exec(body: &str, binary: &Path, _config: &Path) {
    assert!(body.contains(&format!("<string>{}</string>", binary.display())));
    assert!(body.contains("<string>--config</string>"));
}

/// Assert the unit's `ExecStart` carries the resolved binary and config.
#[cfg(not(target_os = "macos"))]
fn assert_exec(body: &str, binary: &Path, config: &Path) {
    assert!(body.contains(&format!(
        "ExecStart=\"{}\" --config \"{}\"",
        binary.display(),
        config.display()
    )));
}

/// Prepare the home, the fake manager and the command for one test.
fn setup(dir: &TempDir) -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
    let home = dir.path().join("home");
    let bin = dir.path().join("bin");
    fs::create_dir_all(&home)?;
    fs::create_dir_all(&bin)?;
    fake_service_manager(&bin)?;
    Ok((home, bin))
}

#[test]
fn daemon_install_render() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (home, bin) = setup(&dir)?;
    let mut command = command(&home, &data_dir(), &bin)?;

    // Act
    let output = command.arg("install").output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(enable_fragment()));
    let body = fs::read_to_string(target(&home))?;
    let binary = fs::canonicalize(env!("CARGO_BIN_EXE_sagemcom-daemon"))?;
    let config = home.join("xdg/sagemcom/daemon.toml");
    assert_keys(&body, &home);
    assert_exec(&body, &binary, &config);
    assert!(!body.contains("SAGEMCOM_PASSWORD"));
    assert!(
        !calls(&bin).exists(),
        "install must not run the service manager"
    );
    Ok(())
}

#[test]
fn daemon_uninstall() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (home, bin) = setup(&dir)?;
    let config = home.join("xdg/sagemcom/daemon.toml");
    let log = home.join("sagemcom-daemon.log");
    fs::create_dir_all(config.parent().expect("the config path has a parent"))?;
    fs::write(&config, "[modem]\nhost = \"192.168.1.1\"\n")?;
    fs::write(&log, "log\n")?;
    let mut install = command(&home, &data_dir(), &bin)?;
    let installed = install.arg("install").output()?;
    assert_eq!(installed.status.code(), Some(0));
    assert!(!calls(&bin).exists());

    // Act
    let mut uninstall = command(&home, &data_dir(), &bin)?;
    let output = uninstall.arg("uninstall").output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(!target(&home).exists());
    assert_eq!(
        fs::read_to_string(&config)?,
        "[modem]\nhost = \"192.168.1.1\"\n"
    );
    assert!(log.is_file());
    assert!(
        calls(&bin).is_file(),
        "uninstall must run the service manager"
    );
    Ok(())
}

#[test]
fn daemon_install_missing_template_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (home, bin) = setup(&dir)?;
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty)?;
    let mut command = command(&home, &empty, &bin)?;

    // Act
    let output = command.arg("install").output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cannot find the service template"));
    assert!(stderr.contains(template_name()));
    Ok(())
}

/// Return the success line that `start` prints on this platform.
#[cfg(target_os = "macos")]
fn started_message() -> &'static str {
    "started ca.buckaway.sagemcom-daemon"
}

/// Return the success line that `start` prints on this platform.
#[cfg(not(target_os = "macos"))]
fn started_message() -> &'static str {
    "started sagemcom-daemon"
}

/// Return the exact calls that `start` records on this platform.
#[cfg(target_os = "macos")]
fn expected_start_calls(home: &Path, bin: &Path) -> Result<String, Box<dyn Error>> {
    let uid = std::os::unix::fs::MetadataExt::uid(&fs::metadata(home)?);
    let launchctl = bin.join("launchctl");
    Ok(format!(
        "{0} print gui/{uid}/ca.buckaway.sagemcom-daemon\n\
         {0} kickstart -k gui/{uid}/ca.buckaway.sagemcom-daemon\n",
        launchctl.display()
    ))
}

/// Return the exact calls that `start` records on this platform.
#[cfg(not(target_os = "macos"))]
#[allow(
    clippy::unnecessary_wraps,
    reason = "mirrors the macOS variant's Result signature"
)]
fn expected_start_calls(_home: &Path, bin: &Path) -> Result<String, Box<dyn Error>> {
    let systemctl = bin.join("systemctl");
    Ok(format!(
        "{0} --user daemon-reload\n{0} --user start sagemcom-daemon\n",
        systemctl.display()
    ))
}

/// Return the exact calls that `start` records when the label is not loaded.
#[cfg(target_os = "macos")]
fn expected_bootstrap_calls(home: &Path, bin: &Path) -> Result<String, Box<dyn Error>> {
    let uid = std::os::unix::fs::MetadataExt::uid(&fs::metadata(home)?);
    let launchctl = bin.join("launchctl");
    Ok(format!(
        "{0} print gui/{uid}/ca.buckaway.sagemcom-daemon\n\
         {0} bootstrap gui/{uid} {1}\n",
        launchctl.display(),
        target(home).display()
    ))
}

#[test]
fn test_daemon_start_after_install_runs_the_manager() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (home, bin) = setup(&dir)?;
    let mut install = command(&home, &data_dir(), &bin)?;
    let installed = install.arg("install").output()?;
    assert_eq!(installed.status.code(), Some(0));
    assert!(!calls(&bin).exists());

    // Act
    let mut start = command(&home, &data_dir(), &bin)?;
    let output = start.arg("start").output()?;

    // Assert — stdout carries the success line only, never the probe output.
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim_end(), started_message(), "stdout: {stdout}");
    assert_eq!(
        fs::read_to_string(calls(&bin))?,
        expected_start_calls(&home, &bin)?
    );
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn test_daemon_start_bootstraps_a_stopped_label() -> Result<(), Box<dyn Error>> {
    // Arrange — an installed plist and a `launchctl print` that reports the
    // label as not loaded.
    let dir = TempDir::new()?;
    let (home, bin) = setup(&dir)?;
    let mut install = command(&home, &data_dir(), &bin)?;
    let installed = install.arg("install").output()?;
    assert_eq!(installed.status.code(), Some(0));
    fs::write(bin.join("print-fails"), "1\n")?;

    // Act
    let mut start = command(&home, &data_dir(), &bin)?;
    let output = start.arg("start").output()?;

    // Assert — the absent label is bootstrapped from the plist path.
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim_end(), started_message(), "stdout: {stdout}");
    assert_eq!(
        fs::read_to_string(calls(&bin))?,
        expected_bootstrap_calls(&home, &bin)?
    );
    Ok(())
}

#[test]
fn test_daemon_start_missing_service_file_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange — no install, so the platform service file is absent.
    let dir = TempDir::new()?;
    let (home, bin) = setup(&dir)?;
    let mut command = command(&home, &data_dir(), &bin)?;

    // Act
    let output = command.arg("start").output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("run `sagemcom-daemon install` first"),
        "stderr: {stderr}"
    );
    assert!(!calls(&bin).exists(), "a missing file runs no manager");
    Ok(())
}
