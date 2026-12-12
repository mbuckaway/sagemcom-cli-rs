// SPDX-License-Identifier: MIT

use std::cell::RefCell;
use std::error::Error;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::{
    DEFAULT_XDG_DATA_DIRS, InstallPaths, Placeholders, ServiceError, bundle_root, install, render,
    render_platform, resolve_bundle, resolve_daemon_binary, start, template_dir, uninstall,
    xdg_data_dirs,
};
use crate::cli::ExitStatus;
use sagemcom_config::paths::Platform;

/// Return the repository packaging directory that holds both templates.
fn packaging_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging")
}

/// Return a path as owned text for an environment table.
fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Set the binary path that the goldens render.
const GOLDEN_BINARY: &str = "/opt/sagemcom/bin/sagemcom-daemon";
/// Set the home directory that the goldens render.
const GOLDEN_HOME: &str = "/Users/operator";
/// Hold the `LaunchAgent` plist that the renderer must reproduce.
const PLIST_GOLDEN: &str =
    include_str!("../../tests/service/golden/ca.buckaway.sagemcom-daemon.plist");
/// Hold the systemd unit that the renderer must reproduce.
const UNIT_GOLDEN: &str = include_str!("../../tests/service/golden/sagemcom-daemon.service");

/// Return the service paths that run one executable and render another.
fn service_paths<'a>(running: &'a Path, binary: &'a Path) -> InstallPaths<'a> {
    InstallPaths {
        binary,
        running,
        config: None,
    }
}

/// Return the service paths that use the platform default config.
fn default_paths(binary: &Path) -> InstallPaths<'_> {
    service_paths(binary, binary)
}

/// Return the fixed environment that both goldens render against.
fn golden_env() -> impl Fn(&str) -> Option<String> {
    env(vec![
        ("HOME", GOLDEN_HOME.to_owned()),
        ("SAGEMCOM_DATA_DIR", path_string(&packaging_dir())),
    ])
}

/// Build an environment lookup from an explicit table.
fn env(pairs: Vec<(&'static str, String)>) -> impl Fn(&str) -> Option<String> {
    move |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.clone())
    }
}

/// Build the environment of one install that reads the repository templates.
fn home_env(home: &Path) -> impl Fn(&str) -> Option<String> {
    env(vec![
        ("HOME", path_string(home)),
        ("SAGEMCOM_DATA_DIR", path_string(&packaging_dir())),
    ])
}

/// Build an empty placeholder table for the renderer tests.
fn empty_placeholders() -> Placeholders {
    Placeholders {
        binary: String::new(),
        config: String::new(),
        label: "ca.buckaway.sagemcom-daemon",
        stderr_log: String::new(),
    }
}

/// Return one command as owned arguments.
fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|value| (*value).to_owned()).collect()
}

/// Write the `LaunchAgent` plist that `start` requires.
fn install_plist(home: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let target = home.join("Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist");
    fs::create_dir_all(target.parent().expect("the plist has a parent"))?;
    fs::write(&target, "plist\n")?;
    Ok(target)
}

/// Write the systemd unit that `start` requires.
fn install_unit(home: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let target = home.join(".config/systemd/user/sagemcom-daemon.service");
    fs::create_dir_all(target.parent().expect("the unit has a parent"))?;
    fs::write(&target, "unit\n")?;
    Ok(target)
}

/// Create the app-bundle executable beside one temporary binary.
fn write_bundle(root: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let bin = root.join("bin");
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon");
    fs::create_dir_all(&bin)?;
    fs::create_dir_all(bundle.parent().expect("the bundle has a parent"))?;
    fs::write(bin.join("sagemcom-daemon"), "")?;
    fs::write(&bundle, "")?;
    Ok(bundle)
}

/// Return a runner that records each call and chooses the macOS probe result.
fn recording_run(
    calls: &RefCell<Vec<Vec<String>>>,
    loaded: bool,
) -> impl Fn(&[&str]) -> io::Result<()> + '_ {
    move |args: &[&str]| {
        calls.borrow_mut().push(owned(args));
        if args.get(1) == Some(&"print") && !loaded {
            Err(io::Error::other("not loaded"))
        } else {
            Ok(())
        }
    }
}

/// Return a runner that records each call and rejects only the direct start.
fn failing_start_run(calls: &RefCell<Vec<Vec<String>>>) -> impl Fn(&[&str]) -> io::Result<()> + '_ {
    move |args: &[&str]| {
        calls.borrow_mut().push(owned(args));
        if args.contains(&"start") {
            Err(io::Error::other("the service manager failed"))
        } else {
            Ok(())
        }
    }
}

#[test]
fn service_template_dir_env_override() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let data = dir.path().join("data");
    fs::create_dir_all(&data)?;
    let env = env(vec![("SAGEMCOM_DATA_DIR", path_string(&data))]);

    // Act
    let result = template_dir(Platform::MacOs, Path::new("/no/such/exe"), &env);

    // Assert
    assert_eq!(result, Ok(data));
    Ok(())
}

#[test]
fn service_template_dir_exe_relative() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let bin = root.join("bin");
    let packaging = root.join("share/sagemcom/packaging");
    fs::create_dir_all(&bin)?;
    fs::create_dir_all(&packaging)?;
    fs::write(bin.join("sagemcom-daemon"), "")?;
    fs::write(packaging.join("ca.buckaway.sagemcom-daemon.plist.in"), "")?;
    let env = env(vec![]);

    // Act
    let result = template_dir(Platform::MacOs, &bin.join("sagemcom-daemon"), &env);

    // Assert
    assert_eq!(result, Ok(packaging));
    Ok(())
}

#[test]
fn service_template_dir_xdg_fallbacks() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    let packaging = second.join("sagemcom/packaging");
    fs::create_dir_all(&first)?;
    fs::create_dir_all(&packaging)?;
    fs::write(packaging.join("ca.buckaway.sagemcom-daemon.plist.in"), "")?;
    let list = format!("{}:{}", first.display(), second.display());
    let env = env(vec![("XDG_DATA_DIRS", list)]);

    // Act
    let result = template_dir(Platform::MacOs, Path::new("/no/such/exe"), &env);

    // Assert
    assert_eq!(result, Ok(packaging));
    Ok(())
}

#[test]
fn service_install_reads_the_template_from_the_running_binary() -> Result<(), Box<dyn Error>> {
    // Arrange — the package keeps the template under the prefix of the
    // running binary and the bundle under libexec.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let home = root.join("home");
    fs::create_dir_all(&home)?;
    let bundle = write_bundle(&root)?;
    let running = root.join("bin/sagemcom-daemon");
    let packaging = root.join("share/sagemcom/packaging");
    fs::create_dir_all(&packaging)?;
    let template = "ca.buckaway.sagemcom-daemon.plist.in";
    fs::copy(packaging_dir().join(template), packaging.join(template))?;
    let env = env(vec![("HOME", path_string(&home))]);

    // Act
    let report = install(Platform::MacOs, service_paths(&running, &bundle), &env)?;

    // Assert — the template came from the running prefix, and the plist runs
    // the bundle instead of the running binary.
    let body = fs::read_to_string(&report.target)?;
    assert!(body.contains(&format!("<string>{}</string>", bundle.display())));
    assert!(!body.contains(&format!("<string>{}</string>", running.display())));
    Ok(())
}

#[test]
fn service_install_outside_a_prefix_is_usage() -> Result<(), Box<dyn Error>> {
    // Arrange — a running binary in a directory that has no prefix share/.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let home = root.join("home");
    fs::create_dir_all(&home)?;
    let running = root.join("loose/sagemcom-daemon");
    fs::create_dir_all(running.parent().expect("the running binary has a parent"))?;
    fs::write(&running, "")?;
    let env = env(vec![("HOME", path_string(&home))]);

    // Act
    let error = install(
        Platform::MacOs,
        service_paths(&running, Path::new("/opt/sagemcom/bin/sagemcom-daemon")),
        &env,
    )
    .expect_err("the prefix holds no template");

    // Assert — the operator still sees the package hint.
    assert_eq!(
        error,
        ServiceError::MissingTemplate {
            name: "ca.buckaway.sagemcom-daemon.plist.in",
        }
    );
    assert_eq!(
        error.to_string(),
        "cannot find the service template ca.buckaway.sagemcom-daemon.plist.in; \
         set SAGEMCOM_DATA_DIR or install the package"
    );
    Ok(())
}

#[test]
fn service_template_missing_is_usage() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    let data = dir.path().join("data");
    fs::create_dir_all(&home)?;
    fs::create_dir_all(&data)?;
    let env = env(vec![
        ("HOME", path_string(&home)),
        ("SAGEMCOM_DATA_DIR", path_string(&data)),
    ]);

    // Act
    let error = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )
    .expect_err("the template is absent");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(
        error
            .to_string()
            .contains("cannot find the service template ca.buckaway.sagemcom-daemon.plist.in")
    );
    Ok(())
}

#[test]
fn service_template_unreadable_is_usage() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    let data = dir.path().join("data");
    fs::create_dir_all(&home)?;
    fs::create_dir_all(data.join("ca.buckaway.sagemcom-daemon.plist.in"))?;
    let env = env(vec![
        ("HOME", path_string(&home)),
        ("SAGEMCOM_DATA_DIR", path_string(&data)),
    ]);

    // Act
    let error = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )
    .expect_err("the template is a directory");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(matches!(error, ServiceError::ReadTemplate { .. }));
    assert!(
        error
            .to_string()
            .contains("cannot read the service template")
    );
    Ok(())
}

#[test]
fn service_other_platform_template_is_usage() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    let data = dir.path().join("data");
    fs::create_dir_all(&home)?;
    fs::create_dir_all(&data)?;
    fs::write(data.join("sagemcom-daemon.service.in"), "")?;
    let env = env(vec![
        ("HOME", path_string(&home)),
        ("SAGEMCOM_DATA_DIR", path_string(&data)),
    ]);

    // Act
    let error = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )
    .expect_err("only the Linux template is present");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(
        error
            .to_string()
            .contains("ca.buckaway.sagemcom-daemon.plist.in")
    );
    Ok(())
}

#[test]
fn service_plist_renders_every_key() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let exe = Path::new("/opt/sagemcom/bin/sagemcom-daemon");

    // Act
    let body = render_platform(Platform::MacOs, default_paths(exe), &env)?;

    // Assert
    assert!(body.contains("<key>Label</key>"));
    assert!(body.contains("<string>ca.buckaway.sagemcom-daemon</string>"));
    assert!(body.contains("<key>ProgramArguments</key>"));
    assert!(body.contains("<string>/opt/sagemcom/bin/sagemcom-daemon</string>"));
    assert!(body.contains("<string>--config</string>"));
    assert!(body.contains(&path_string(&home.join(".config/sagemcom/daemon.toml"))));
    assert!(body.contains("<key>RunAtLoad</key>"));
    assert!(body.contains("<key>KeepAlive</key>"));
    assert!(body.contains("<key>Umask</key>"));
    assert!(body.contains("<!-- 0o077 -->"));
    assert!(body.contains("<integer>63</integer>"));
    assert!(!body.contains("<key>StandardOutPath</key>"));
    assert!(body.contains(&path_string(
        &home.join("Library/Logs/sagemcom-daemon.err.log")
    )));
    assert!(!body.contains("{{"));
    Ok(())
}

#[test]
fn service_plist_umask_is_decimal_63() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);

    // Act
    let body = render_platform(
        Platform::MacOs,
        default_paths(Path::new("/opt/sagemcom/bin/sagemcom-daemon")),
        &env,
    )?;

    // Assert — launchd reads the integer as decimal, so umask 0o077 is 63.
    assert!(body.contains("<!-- 0o077 -->"));
    assert!(body.contains("<integer>63</integer>"));
    assert!(!body.contains("<integer>077</integer>"));
    Ok(())
}

#[test]
fn service_plist_escapes_xml() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let binary = Path::new("/opt/a&b<c>/sagemcom-daemon");

    // Act
    let body = render_platform(Platform::MacOs, default_paths(binary), &env)?;

    // Assert
    assert!(body.contains("<string>/opt/a&amp;b&lt;c&gt;/sagemcom-daemon</string>"));
    Ok(())
}

#[test]
fn service_unit_renders_every_key() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let exe = Path::new("/opt/sagemcom/bin/sagemcom-daemon");

    // Act
    let body = render_platform(Platform::Linux, default_paths(exe), &env)?;

    // Assert
    assert!(body.contains("Description=sagemcom modem connectivity monitor"));
    assert!(body.contains("After=network-online.target"));
    assert!(body.contains("Wants=network-online.target"));
    assert!(body.contains("Type=simple"));
    assert!(body.contains(
        "ExecStart=\"/opt/sagemcom/bin/sagemcom-daemon\" --config \"%h/.config/sagemcom/daemon.toml\""
    ));
    assert!(body.contains("Restart=on-failure"));
    assert!(body.contains("RestartSec=10"));
    assert!(body.contains("TimeoutStopSec=10"));
    assert!(body.contains("UMask=0077"));
    assert!(body.contains("WantedBy=default.target"));
    assert!(!body.contains("{{"));
    Ok(())
}

#[test]
fn service_unit_uses_percent_h_for_the_default_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);

    // Act
    let body = render_platform(
        Platform::Linux,
        default_paths(Path::new("/opt/sagemcom/bin/sagemcom-daemon")),
        &env,
    )?;

    // Assert
    assert!(body.contains(
        "ExecStart=\"/opt/sagemcom/bin/sagemcom-daemon\" --config \"%h/.config/sagemcom/daemon.toml\""
    ));
    Ok(())
}

#[test]
fn service_unit_uses_an_absolute_custom_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let paths = InstallPaths {
        binary: Path::new("/opt/sagemcom/bin/sagemcom-daemon"),
        running: Path::new("/opt/sagemcom/bin/sagemcom-daemon"),
        config: Some(Path::new("/etc/sagemcom/daemon.toml")),
    };

    // Act
    let body = render_platform(Platform::Linux, paths, &env)?;

    // Assert
    assert!(body.contains(
        "ExecStart=\"/opt/sagemcom/bin/sagemcom-daemon\" --config \"/etc/sagemcom/daemon.toml\""
    ));
    Ok(())
}

#[test]
fn service_install_makes_a_relative_config_absolute() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let relative = Path::new("daemon.toml");
    let paths = InstallPaths {
        binary: Path::new("/opt/sagemcom/bin/sagemcom-daemon"),
        running: Path::new("/opt/sagemcom/bin/sagemcom-daemon"),
        config: Some(relative),
    };

    // Act
    let body = render_platform(Platform::MacOs, paths, &env)?;

    // Assert — launchd would resolve a relative path against `/`.
    let absolute = std::env::current_dir()?.join(relative);
    assert!(body.contains(&path_string(&absolute)));
    Ok(())
}

#[test]
fn service_unit_quotes_a_path_with_spaces() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let paths = InstallPaths {
        binary: Path::new("/opt/sagemcom/bin/sagemcom-daemon"),
        running: Path::new("/opt/sagemcom/bin/sagemcom-daemon"),
        config: Some(Path::new("/tmp/with space/daemon.toml")),
    };

    // Act
    let body = render_platform(Platform::Linux, paths, &env)?;

    // Assert
    assert!(body.contains(
        "ExecStart=\"/opt/sagemcom/bin/sagemcom-daemon\" --config \"/tmp/with space/daemon.toml\""
    ));
    Ok(())
}

#[test]
fn service_unit_escapes_a_percent_in_a_custom_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let paths = InstallPaths {
        binary: Path::new("/opt/sagemcom/bin/sagemcom-daemon"),
        running: Path::new("/opt/sagemcom/bin/sagemcom-daemon"),
        config: Some(Path::new("/tmp/100%/daemon.toml")),
    };

    // Act
    let body = render_platform(Platform::Linux, paths, &env)?;

    // Assert — systemd expands a literal `%` unless it is doubled.
    assert!(body.contains("--config \"/tmp/100%%/daemon.toml\""));
    Ok(())
}

/// Assert the `LaunchAgent` keys that `CI-AND-RELEASE.md` §7.2 requires.
fn assert_plist_keys(body: &str) {
    assert!(body.contains("<key>Label</key>"));
    assert!(body.contains("<string>ca.buckaway.sagemcom-daemon</string>"));
    assert!(body.contains("<key>ProgramArguments</key>"));
    assert!(body.contains("<string>--config</string>"));
    assert!(body.contains("<key>RunAtLoad</key>"));
    assert!(body.contains("<key>KeepAlive</key>"));
    assert!(body.contains("<key>Umask</key>"));
    assert!(body.contains("<!-- 0o077 -->"));
    assert!(body.contains("<integer>63</integer>"));
    assert!(!body.contains("<key>StandardOutPath</key>"));
    assert!(body.contains("<key>StandardErrorPath</key>"));
}

/// Assert the systemd keys that `CI-AND-RELEASE.md` §7.3 requires.
fn assert_unit_keys(body: &str) {
    assert!(body.contains("Description=sagemcom modem connectivity monitor"));
    assert!(body.contains("After=network-online.target"));
    assert!(body.contains("Wants=network-online.target"));
    assert!(body.contains("Type=simple"));
    assert!(body.contains(
        "ExecStart=\"/opt/sagemcom/bin/sagemcom-daemon\" --config \"%h/.config/sagemcom/daemon.toml\""
    ));
    assert!(body.contains("Restart=on-failure"));
    assert!(body.contains("RestartSec=10"));
    assert!(body.contains("TimeoutStopSec=10"));
    assert!(body.contains("UMask=0077"));
    assert!(body.contains("WantedBy=default.target"));
}

#[test]
fn daemon_templates_match_the_goldens() -> Result<(), Box<dyn Error>> {
    // The goldens render fixed inputs: the binary
    // `/opt/sagemcom/bin/sagemcom-daemon`, the home `/Users/operator`, the
    // config `/Users/operator/.config/sagemcom/daemon.toml`, and the standard
    // error log `/Users/operator/Library/Logs/sagemcom-daemon.err.log`.
    // Arrange
    let env = golden_env();
    let paths = default_paths(Path::new(GOLDEN_BINARY));

    // Act
    let plist = render_platform(Platform::MacOs, paths, &env)?;
    let unit = render_platform(Platform::Linux, paths, &env)?;

    // Assert
    assert_eq!(plist, PLIST_GOLDEN);
    assert_eq!(unit, UNIT_GOLDEN);
    assert_plist_keys(&plist);
    assert_unit_keys(&unit);
    assert!(!plist.contains("SAGEMCOM_PASSWORD"));
    assert!(!unit.contains("SAGEMCOM_PASSWORD"));
    assert!(!plist.contains("password"));
    assert!(!unit.contains("password"));
    Ok(())
}

#[test]
fn daemon_template_changed_path_fails() -> Result<(), Box<dyn Error>> {
    // Arrange
    let env = golden_env();
    let paths = default_paths(Path::new("/usr/bin/sagemcom-daemon"));

    // Act
    let unit = render_platform(Platform::Linux, paths, &env)?;

    // Assert
    assert_ne!(unit, UNIT_GOLDEN);
    assert!(unit.contains(
        "ExecStart=\"/usr/bin/sagemcom-daemon\" --config \"%h/.config/sagemcom/daemon.toml\""
    ));
    Ok(())
}

#[test]
fn service_render_rejects_an_unresolved_placeholder() {
    // Arrange
    let placeholders = empty_placeholders();

    // Act
    let result = render("value={{NOPE}}", &placeholders);

    // Assert
    assert!(matches!(
        result,
        Err(ServiceError::UnknownPlaceholder { ref token }) if token == "NOPE"
    ));
}

#[test]
fn service_render_does_not_reexpand_a_value() {
    // Arrange
    let placeholders = Placeholders {
        binary: "{{CONFIG}}".to_owned(),
        ..empty_placeholders()
    };

    // Act
    let result = render("{{BINARY}}", &placeholders);

    // Assert
    assert_eq!(result, Ok("{{CONFIG}}".to_owned()));
}

#[test]
fn service_render_rejects_a_control_character() {
    // Arrange
    let placeholders = Placeholders {
        binary: "line\nbreak".to_owned(),
        ..empty_placeholders()
    };

    // Act
    let result = render("{{BINARY}}", &placeholders);

    // Assert
    assert!(matches!(
        result,
        Err(ServiceError::ControlCharacter { ref token }) if token == "BINARY"
    ));
}

#[test]
fn service_install_prints_the_enable_command_on_macos() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let exe = Path::new("/opt/sagemcom/bin/sagemcom-daemon");

    // Act
    let report = install(Platform::MacOs, default_paths(exe), &env)?;

    // Assert
    let uid = fs::metadata(&home)?.uid();
    let target = home.join("Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist");
    assert_eq!(report.target, target);
    assert_eq!(
        report.enable,
        format!("launchctl bootstrap gui/{uid} {}", target.display())
    );
    let mode = fs::metadata(&target)?.permissions().mode() & 0o777;
    assert_eq!(mode, 0o644);
    Ok(())
}

#[test]
fn service_install_prints_the_enable_command_on_linux() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    let xdg = home.join("xdg");
    fs::create_dir_all(&home)?;
    let env = env(vec![
        ("HOME", path_string(&home)),
        ("XDG_CONFIG_HOME", path_string(&xdg)),
        ("SAGEMCOM_DATA_DIR", path_string(&packaging_dir())),
    ]);
    let exe = Path::new("/opt/sagemcom/bin/sagemcom-daemon");

    // Act
    let report = install(Platform::Linux, default_paths(exe), &env)?;

    // Assert
    assert_eq!(
        report.target,
        xdg.join("systemd/user/sagemcom-daemon.service")
    );
    assert_eq!(
        report.enable,
        "systemctl --user daemon-reload && systemctl --user enable --now sagemcom-daemon"
    );
    let body = fs::read_to_string(&report.target)?;
    let config = xdg.join("sagemcom/daemon.toml");
    let exec = format!(
        "ExecStart=\"/opt/sagemcom/bin/sagemcom-daemon\" --config \"{}\"",
        config.display()
    );
    assert!(body.contains(exec.as_str()));
    Ok(())
}

#[test]
fn service_install_replaces_a_planted_symlink() -> Result<(), Box<dyn Error>> {
    // Arrange — a victim file and a symlink at the service-file target.
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let target = home.join("Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist");
    fs::create_dir_all(target.parent().expect("the target has a parent"))?;
    let victim = dir.path().join("victim");
    fs::write(&victim, "victim\n")?;
    std::os::unix::fs::symlink(&victim, &target)?;

    // Act
    let report = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )?;

    // Assert — the rename replaces the symlink and never follows it.
    assert_eq!(report.target, target);
    assert_eq!(fs::read_to_string(&victim)?, "victim\n");
    assert!(!fs::symlink_metadata(&target)?.file_type().is_symlink());
    assert!(fs::read_to_string(&target)?.contains("<key>Label</key>"));
    Ok(())
}

#[test]
fn service_install_failure_keeps_the_old_file() -> Result<(), Box<dyn Error>> {
    // Arrange — an installed file in a directory that refuses new entries.
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    let parent = home.join("Library/LaunchAgents");
    fs::create_dir_all(&parent)?;
    let target = parent.join("ca.buckaway.sagemcom-daemon.plist");
    fs::write(&target, "old\n")?;
    let env = home_env(&home);
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o500))?;

    // Act
    let result = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    );
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700))?;

    // Assert — a failed temporary write never truncates the old file.
    let error = result.expect_err("the parent refuses the temporary file");
    assert!(matches!(error, ServiceError::Write { .. }));
    assert_eq!(fs::read_to_string(&target)?, "old\n");
    Ok(())
}

#[test]
fn service_install_home_missing_is_usage() {
    // Arrange
    let env = env(vec![("SAGEMCOM_DATA_DIR", path_string(&packaging_dir()))]);

    // Act
    let error = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )
    .expect_err("HOME is absent");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert_eq!(
        error.to_string(),
        "cannot resolve the home directory: set HOME"
    );
}

#[test]
fn service_install_parent_failure_is_usage() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    let blocker = home.join("Library/LaunchAgents");
    fs::create_dir_all(home.join("Library"))?;
    fs::write(&blocker, "not a directory")?;
    let env = home_env(&home);

    // Act
    let error = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )
    .expect_err("the parent is a file");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(matches!(error, ServiceError::Write { .. }));
    Ok(())
}

#[test]
fn service_uninstall_runs_stop_and_removes_the_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let installed = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )?;
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(
            args.iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>(),
        );
        Err(io::Error::other("the stop failed"))
    };

    // Act
    let report = uninstall(Platform::MacOs, &env, &run)?;

    // Assert
    let uid = fs::metadata(&home)?.uid();
    assert_eq!(report.target, installed.target);
    assert!(report.removed);
    assert!(!installed.target.exists());
    assert_eq!(
        calls.borrow().clone(),
        vec![vec![
            "launchctl".to_owned(),
            "bootout".to_owned(),
            format!("gui/{uid}/ca.buckaway.sagemcom-daemon"),
        ]]
    );
    Ok(())
}

#[test]
fn service_uninstall_is_idempotent() -> Result<(), Box<dyn Error>> {
    // Arrange — no installed service file, but a fake service manager.
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(
            args.iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>(),
        );
        Ok(())
    };

    // Act
    let report = uninstall(Platform::MacOs, &env, &run)?;

    // Assert — the stop still runs; the absent file is not an error.
    let uid = fs::metadata(&home)?.uid();
    assert!(!report.removed);
    assert_eq!(
        calls.borrow().clone(),
        vec![vec![
            "launchctl".to_owned(),
            "bootout".to_owned(),
            format!("gui/{uid}/ca.buckaway.sagemcom-daemon"),
        ]]
    );
    Ok(())
}

#[test]
fn service_uninstall_leaves_config_and_logs() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let installed = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )?;
    let config = home.join(".config/sagemcom/daemon.toml");
    let log = home.join("Library/Logs/sagemcom-daemon.log");
    fs::create_dir_all(config.parent().expect("the config path has a parent"))?;
    fs::create_dir_all(log.parent().expect("the log path has a parent"))?;
    fs::write(&config, "config\n")?;
    fs::write(&log, "log\n")?;
    let run = |_args: &[&str]| Ok(());

    // Act
    uninstall(Platform::MacOs, &env, &run)?;

    // Assert
    assert!(!installed.target.exists());
    assert!(config.is_file());
    assert!(log.is_file());
    Ok(())
}

#[test]
fn service_linux_install_without_xdg_uses_the_home_default() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);

    // Act
    let report = install(
        Platform::Linux,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )?;

    // Assert
    assert_eq!(
        report.target,
        home.join(".config/systemd/user/sagemcom-daemon.service")
    );
    Ok(())
}

#[test]
fn service_uninstall_linux_runs_both_stop_commands() -> Result<(), Box<dyn Error>> {
    // Arrange — record each call and whether the unit file still exists.
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let installed = install(
        Platform::Linux,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )?;
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls
            .borrow_mut()
            .push((owned(args), installed.target.exists()));
        Ok(())
    };

    // Act
    let report = uninstall(Platform::Linux, &env, &run)?;

    // Assert — disable, remove, then daemon-reload loads the removal.
    assert!(report.removed);
    assert!(!installed.target.exists());
    assert_eq!(
        calls.borrow().clone(),
        vec![
            (
                owned(&["systemctl", "--user", "disable", "--now", "sagemcom-daemon"]),
                true,
            ),
            (owned(&["systemctl", "--user", "daemon-reload"]), false),
        ]
    );
    Ok(())
}

#[test]
fn service_uninstall_stops_even_when_the_file_is_absent() -> Result<(), Box<dyn Error>> {
    // Arrange — no unit file, but the service manager must still stop.
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(owned(args));
        Ok(())
    };

    // Act
    let report = uninstall(Platform::Linux, &env, &run)?;

    // Assert
    assert!(!report.removed);
    assert_eq!(
        calls.borrow().clone(),
        vec![
            owned(&["systemctl", "--user", "disable", "--now", "sagemcom-daemon"]),
            owned(&["systemctl", "--user", "daemon-reload"]),
        ]
    );
    Ok(())
}

#[test]
fn service_render_rejects_an_unclosed_token() {
    // Arrange
    let placeholders = empty_placeholders();

    // Act
    let result = render("value={{BINARY", &placeholders);

    // Assert
    assert_eq!(result, Err(ServiceError::UnclosedPlaceholder));
}

#[test]
fn service_install_write_failure_is_usage() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    let target = home.join("Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist");
    fs::create_dir_all(&target)?;
    let env = home_env(&home);

    // Act
    let error = install(
        Platform::MacOs,
        default_paths(Path::new("/bin/sagemcom-daemon")),
        &env,
    )
    .expect_err("the target is a directory");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(matches!(error, ServiceError::Write { .. }));
    Ok(())
}

#[test]
fn service_template_dir_permission_error_is_read_template() -> Result<(), Box<dyn Error>> {
    // Arrange — a data directory the process cannot search.
    let dir = TempDir::new()?;
    let blocked = dir.path().join("blocked");
    fs::create_dir(&blocked)?;
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000))?;
    let env = env(vec![("XDG_DATA_DIRS", path_string(&blocked))]);

    // Act
    let result = template_dir(Platform::MacOs, Path::new("/no/such/exe"), &env);
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700))?;

    // Assert — a permission error is not "missing".
    let expected = blocked.join("sagemcom/packaging/ca.buckaway.sagemcom-daemon.plist.in");
    assert!(matches!(
        result,
        Err(ServiceError::ReadTemplate { ref path, .. }) if *path == expected
    ));
    Ok(())
}

#[test]
fn service_template_dir_macos_ignores_the_linux_default() {
    // Arrange
    let no_env = env(vec![]);

    // Act
    let mac = xdg_data_dirs(Platform::MacOs, &no_env);

    // Assert — macOS never searches the Linux system data directories.
    assert_eq!(mac, None);
}

#[test]
fn service_template_dir_linux_uses_the_default_when_xdg_is_unset() {
    // Arrange
    let no_env = env(vec![]);

    // Act
    let linux = xdg_data_dirs(Platform::Linux, &no_env);

    // Assert
    assert_eq!(linux, Some(DEFAULT_XDG_DATA_DIRS.to_owned()));
}

#[test]
fn test_service_start_macos_not_loaded_bootstraps() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    let plist = install_plist(&home)?;
    let env = home_env(&home);
    let calls = RefCell::new(Vec::new());
    let run = recording_run(&calls, false);

    // Act
    let report = start(Platform::MacOs, &env, &run)?;

    // Assert — bootstrap takes a domain and the plist path, not a service target.
    let uid = fs::metadata(&home)?.uid();
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/ca.buckaway.sagemcom-daemon");
    let target = path_string(&plist);
    assert_eq!(report.service, "ca.buckaway.sagemcom-daemon");
    assert_eq!(
        calls.borrow().clone(),
        vec![
            owned(&["launchctl", "print", &service]),
            owned(&["launchctl", "bootstrap", &domain, &target]),
        ]
    );
    Ok(())
}

#[test]
fn test_service_start_macos_loaded_kickstarts() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    install_plist(&home)?;
    let env = home_env(&home);
    let calls = RefCell::new(Vec::new());
    let run = recording_run(&calls, true);

    // Act
    let report = start(Platform::MacOs, &env, &run)?;

    // Assert
    let uid = fs::metadata(&home)?.uid();
    let service = format!("gui/{uid}/ca.buckaway.sagemcom-daemon");
    assert_eq!(report.service, "ca.buckaway.sagemcom-daemon");
    assert_eq!(
        calls.borrow().clone(),
        vec![
            owned(&["launchctl", "print", &service]),
            owned(&["launchctl", "kickstart", "-k", &service]),
        ]
    );
    Ok(())
}

#[test]
fn test_service_start_linux_reloads_then_starts() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    install_unit(&home)?;
    let env = home_env(&home);
    let calls = RefCell::new(Vec::new());
    let run = recording_run(&calls, true);

    // Act
    let report = start(Platform::Linux, &env, &run)?;

    // Assert
    assert_eq!(report.service, "sagemcom-daemon");
    assert_eq!(
        calls.borrow().clone(),
        vec![
            owned(&["systemctl", "--user", "daemon-reload"]),
            owned(&["systemctl", "--user", "start", "sagemcom-daemon"]),
        ]
    );
    Ok(())
}

#[test]
fn test_service_start_macos_missing_plist_is_usage() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let calls = RefCell::new(Vec::new());
    let run = recording_run(&calls, false);

    // Act
    let error = start(Platform::MacOs, &env, &run).expect_err("the plist is absent");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(
        error
            .to_string()
            .contains("run `sagemcom-daemon install` first")
    );
    assert_eq!(calls.borrow().len(), 0);
    Ok(())
}

#[test]
fn test_service_start_linux_missing_unit_is_usage() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    fs::create_dir_all(&home)?;
    let env = home_env(&home);
    let calls = RefCell::new(Vec::new());
    let run = recording_run(&calls, true);

    // Act
    let error = start(Platform::Linux, &env, &run).expect_err("the unit is absent");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(
        error
            .to_string()
            .contains("run `sagemcom-daemon install` first")
    );
    assert_eq!(calls.borrow().len(), 0);
    Ok(())
}

#[test]
fn test_service_start_macos_missing_home_is_usage() {
    // Arrange
    let env = env(vec![]);
    let calls = RefCell::new(Vec::new());
    let run = recording_run(&calls, false);

    // Act
    let error = start(Platform::MacOs, &env, &run).expect_err("HOME is absent");

    // Assert
    assert_eq!(error, ServiceError::Home);
    assert_eq!(error.status(), ExitStatus::Usage);
    assert_eq!(calls.borrow().len(), 0);
}

#[test]
fn test_service_start_linux_missing_home_is_usage() {
    // Arrange
    let env = env(vec![]);
    let calls = RefCell::new(Vec::new());
    let run = recording_run(&calls, true);

    // Act
    let error = start(Platform::Linux, &env, &run).expect_err("HOME is absent");

    // Assert
    assert_eq!(error, ServiceError::Home);
    assert_eq!(error.status(), ExitStatus::Usage);
    assert_eq!(calls.borrow().len(), 0);
}

#[test]
fn test_service_start_macos_unreadable_home_is_usage() {
    // Arrange — HOME names a directory whose metadata cannot be read.
    let env = env(vec![("HOME", "/no/such/sagemcom-home".to_owned())]);
    let calls = RefCell::new(Vec::new());
    let run = recording_run(&calls, false);

    // Act
    let error = start(Platform::MacOs, &env, &run).expect_err("the home is absent");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(matches!(error, ServiceError::HomeRead { .. }));
    assert_eq!(calls.borrow().len(), 0);
}

#[test]
fn test_service_start_macos_bootstrap_failure_is_usage() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    install_plist(&home)?;
    let env = home_env(&home);
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(owned(args));
        Err(io::Error::other("launchctl failed"))
    };

    // Act
    let error = start(Platform::MacOs, &env, &run).expect_err("the bootstrap fails");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(
        error
            .to_string()
            .starts_with("cannot start the service: launchctl failed")
    );
    assert_eq!(calls.borrow().len(), 2);
    Ok(())
}

#[test]
fn test_service_start_linux_reload_failure_names_loginctl() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    install_unit(&home)?;
    let env = env(vec![
        ("HOME", path_string(&home)),
        ("USER", "alice".to_owned()),
    ]);
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(owned(args));
        Err(io::Error::other("systemctl failed"))
    };

    // Act
    let error = start(Platform::Linux, &env, &run).expect_err("the reload fails");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(
        error
            .to_string()
            .contains("run `loginctl enable-linger alice`")
    );
    assert_eq!(
        calls.borrow().clone(),
        vec![owned(&["systemctl", "--user", "daemon-reload"])]
    );
    Ok(())
}

#[test]
fn test_service_start_linux_start_failure_names_loginctl() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    install_unit(&home)?;
    let env = env(vec![
        ("HOME", path_string(&home)),
        ("USER", "alice".to_owned()),
    ]);
    let calls = RefCell::new(Vec::new());
    let run = failing_start_run(&calls);

    // Act
    let error = start(Platform::Linux, &env, &run).expect_err("the start fails");

    // Assert
    assert_eq!(error.status(), ExitStatus::Usage);
    assert!(
        error
            .to_string()
            .contains("run `loginctl enable-linger alice`")
    );
    assert_eq!(
        calls.borrow().clone(),
        vec![
            owned(&["systemctl", "--user", "daemon-reload"]),
            owned(&["systemctl", "--user", "start", "sagemcom-daemon"]),
        ]
    );
    Ok(())
}

#[test]
fn test_service_start_linux_hint_uses_logname_when_user_is_blank() -> Result<(), Box<dyn Error>> {
    // Arrange — an empty USER must not win over LOGNAME.
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    install_unit(&home)?;
    let env = env(vec![
        ("HOME", path_string(&home)),
        ("USER", String::new()),
        ("LOGNAME", "bob".to_owned()),
    ]);
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(owned(args));
        Err(io::Error::other("systemctl failed"))
    };

    // Act
    let error = start(Platform::Linux, &env, &run).expect_err("the reload fails");

    // Assert
    assert!(
        error
            .to_string()
            .contains("run `loginctl enable-linger bob`")
    );
    Ok(())
}

#[test]
fn test_service_start_linux_hint_uses_the_placeholder_without_a_user() -> Result<(), Box<dyn Error>>
{
    // Arrange
    let dir = TempDir::new()?;
    let home = dir.path().join("home");
    install_unit(&home)?;
    let env = env(vec![("HOME", path_string(&home))]);
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(owned(args));
        Err(io::Error::other("systemctl failed"))
    };

    // Act
    let error = start(Platform::Linux, &env, &run).expect_err("the reload fails");

    // Assert
    assert!(
        error
            .to_string()
            .contains("run `loginctl enable-linger <user>`")
    );
    Ok(())
}

#[test]
fn test_service_resolve_env_override_wins() -> Result<(), Box<dyn Error>> {
    // Arrange — a real bundle and a competing environment override.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    write_bundle(&root)?;
    let exe = root.join("bin/sagemcom-daemon");
    let override_path = root.join("custom/sagemcom-daemon");
    let env = env(vec![(
        "SAGEMCOM_DAEMON_BINARY",
        path_string(&override_path),
    )]);

    // Act
    let resolved = resolve_daemon_binary(&exe, &env);

    // Assert
    assert_eq!(resolved, override_path);
    Ok(())
}

#[test]
fn test_service_resolve_bundle_present_wins_over_the_exe() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let bundle = write_bundle(&root)?;
    let exe = root.join("bin/sagemcom-daemon");
    let no_env = env(vec![]);

    // Act
    let resolved = resolve_daemon_binary(&exe, &no_env);

    // Assert — the bundle sits at `<dir(exe)>/../libexec/...` and the file exists.
    assert_eq!(resolved.canonicalize()?, bundle.canonicalize()?);
    Ok(())
}

#[test]
fn test_service_resolve_without_bundle_falls_back_to_the_exe() -> Result<(), Box<dyn Error>> {
    // Arrange — a binary with no app bundle beside it.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let exe = root.join("bin/sagemcom-daemon");
    fs::create_dir_all(exe.parent().expect("the exe has a parent"))?;
    fs::write(&exe, "")?;
    let no_env = env(vec![]);

    // Act
    let resolved = resolve_daemon_binary(&exe, &no_env);

    // Assert
    assert_eq!(resolved, exe);
    Ok(())
}

#[test]
fn test_service_resolve_empty_env_falls_through_to_the_bundle() -> Result<(), Box<dyn Error>> {
    // Arrange — an empty override must not win over the bundle.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let bundle = write_bundle(&root)?;
    let exe = root.join("bin/sagemcom-daemon");
    let env = env(vec![("SAGEMCOM_DAEMON_BINARY", String::new())]);

    // Act
    let resolved = resolve_daemon_binary(&exe, &env);

    // Assert
    assert_eq!(resolved.canonicalize()?, bundle.canonicalize()?);
    Ok(())
}

#[test]
fn test_service_resolve_root_exe_falls_back_to_the_exe() {
    // Arrange — the filesystem root has no parent directory.
    let no_env = env(vec![]);
    let exe = Path::new("/");

    // Act
    let resolved = resolve_daemon_binary(exe, &no_env);

    // Assert
    assert_eq!(resolved, PathBuf::from("/"));
}

#[test]
fn test_service_resolve_bundle_returns_the_app_ancestor() -> Result<(), Box<dyn Error>> {
    // Arrange — a real bundle beside the running binary.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    write_bundle(&root)?;
    let exe = root.join("bin/sagemcom-daemon");
    let no_env = env(vec![]);

    // Act
    let bundle = resolve_bundle(&exe, &no_env);

    // Assert
    assert_eq!(
        bundle,
        Some(root.join("libexec/sagemcom/sagemcom-daemon.app"))
    );
    Ok(())
}

#[test]
fn test_service_resolve_bundle_for_a_source_build_is_none() -> Result<(), Box<dyn Error>> {
    // Arrange — a binary with no app bundle beside it.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let exe = root.join("bin/sagemcom-daemon");
    fs::create_dir_all(exe.parent().expect("the exe has a parent"))?;
    fs::write(&exe, "")?;
    let no_env = env(vec![]);

    // Act
    let bundle = resolve_bundle(&exe, &no_env);

    // Assert
    assert_eq!(bundle, None);
    Ok(())
}

#[test]
fn test_service_resolve_bundle_env_override_under_macos_is_some() -> Result<(), Box<dyn Error>> {
    // Arrange — an override that names a bundle executable.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let binary = root.join("My.app/Contents/MacOS/sagemcom-daemon");
    let env = env(vec![("SAGEMCOM_DAEMON_BINARY", path_string(&binary))]);

    // Act
    let bundle = resolve_bundle(Path::new("/opt/bin/sagemcom-daemon"), &env);

    // Assert
    assert_eq!(bundle, Some(root.join("My.app")));
    Ok(())
}

#[test]
fn test_service_bundle_root_returns_the_app_ancestor() {
    // Arrange
    let binary =
        Path::new("/opt/libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(
        bundle,
        Some(PathBuf::from("/opt/libexec/sagemcom/sagemcom-daemon.app"))
    );
}

#[test]
fn test_service_bundle_root_without_a_parent_is_none() {
    // Act
    let bundle = bundle_root(Path::new("/"));

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_service_bundle_root_without_a_file_name_is_none() {
    // Arrange — the `Contents` directory is the filesystem root.
    let binary = Path::new("/MacOS/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_service_bundle_root_without_macos_is_none() {
    // Arrange — the parent directory is not named `MacOS`.
    let binary = Path::new("/opt/foo.app/Other/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_service_bundle_root_without_contents_is_none() {
    // Arrange — the grandparent directory is not named `Contents`.
    let binary = Path::new("/opt/foo.app/MacOS/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_service_bundle_root_with_a_missing_extension_is_none() {
    // Arrange — the bundle directory has no `.app` extension.
    let binary = Path::new("/opt/foo/Contents/MacOS/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_service_bundle_root_with_a_non_app_extension_is_none() {
    // Arrange — the bundle directory ends in `.bin`.
    let binary = Path::new("/opt/foo.bin/Contents/MacOS/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}
