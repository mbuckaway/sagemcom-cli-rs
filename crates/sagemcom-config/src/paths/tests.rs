// SPDX-License-Identifier: MIT

//! Unit tests for the platform default paths.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::{
    MAX_SOCKET_PATH, Platform, bundle_root, default_log_path, default_socket_path,
    resolve_daemon_binary,
};

/// Return the platform that the test binary was built for.
fn target_platform() -> Platform {
    if std::env::consts::OS == "macos" {
        Platform::MacOs
    } else {
        Platform::Linux
    }
}

/// Return the socket-path limit of the test binary's platform.
fn target_socket_limit() -> usize {
    match std::env::consts::OS {
        "linux" => 107,
        _ => 103,
    }
}

#[test]
fn test_paths_current_returns_the_target_platform() {
    // Act
    let platform = Platform::current();

    // Assert
    assert_eq!(platform, target_platform());
}

#[test]
fn test_paths_socket_limit_matches_the_target_platform() {
    // Act
    let limit = MAX_SOCKET_PATH;

    // Assert
    assert_eq!(limit, target_socket_limit());
}

#[test]
fn test_paths_macos_with_home_returns_library_socket() {
    // Act
    let result = default_socket_path(Platform::MacOs, Some(Path::new("/Users/ada")), None);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from(
            "/Users/ada/Library/Application Support/sagemcom/daemon.sock"
        ))
    );
}

#[test]
fn test_paths_macos_without_home_returns_none() {
    // Act
    let result = default_socket_path(Platform::MacOs, None, None);

    // Assert
    assert_eq!(result, None);
}

#[test]
fn test_paths_macos_ignores_runtime_dir_without_home() {
    // Act
    let result = default_socket_path(Platform::MacOs, None, Some("/run/user/501"));

    // Assert
    assert_eq!(result, None);
}

#[test]
fn test_paths_linux_with_runtime_dir_returns_runtime_socket() {
    // Act
    let result = default_socket_path(Platform::Linux, None, Some("/run/user/501"));

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/run/user/501/sagemcom-daemon.sock"))
    );
}

#[test]
fn test_paths_linux_prefers_runtime_dir_over_home() {
    // Act
    let result = default_socket_path(
        Platform::Linux,
        Some(Path::new("/home/ada")),
        Some("/run/user/501"),
    );

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/run/user/501/sagemcom-daemon.sock"))
    );
}

#[test]
fn test_paths_linux_empty_runtime_dir_falls_back_to_home() {
    // Act
    let result = default_socket_path(Platform::Linux, Some(Path::new("/home/ada")), Some(""));

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/home/ada/.local/state/sagemcom/daemon.sock"))
    );
}

#[test]
fn test_paths_linux_without_runtime_dir_uses_home() {
    // Act
    let result = default_socket_path(Platform::Linux, Some(Path::new("/home/ada")), None);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/home/ada/.local/state/sagemcom/daemon.sock"))
    );
}

#[test]
fn test_paths_linux_without_home_returns_none() {
    // Act
    let result = default_socket_path(Platform::Linux, None, None);

    // Assert
    assert_eq!(result, None);
}

#[test]
fn test_paths_linux_empty_runtime_dir_without_home_returns_none() {
    // Act
    let result = default_socket_path(Platform::Linux, None, Some(""));

    // Assert
    assert_eq!(result, None);
}

#[test]
fn test_paths_log_macos_with_home_returns_library_log() {
    // Act
    let result = default_log_path(Platform::MacOs, Some(Path::new("/Users/ada")));

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/Users/ada/Library/Logs/sagemcom-daemon.log"))
    );
}

#[test]
fn test_paths_log_macos_without_home_returns_none() {
    // Act
    let result = default_log_path(Platform::MacOs, None);

    // Assert
    assert_eq!(result, None);
}

#[test]
fn test_paths_log_linux_returns_none() {
    // Act
    let result = default_log_path(Platform::Linux, Some(Path::new("/home/ada")));

    // Assert
    assert_eq!(result, None);
}

/// Return a path as owned text for an environment table.
fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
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

/// Write a binary and the app bundle that sits beside it.
fn write_bundle(root: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let bin = root.join("bin");
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon");
    fs::create_dir_all(&bin)?;
    fs::create_dir_all(bundle.parent().expect("the bundle has a parent"))?;
    fs::write(bin.join("sagemcom-daemon"), "")?;
    fs::write(&bundle, "")?;
    Ok(bundle)
}

#[test]
fn test_paths_resolve_env_override_wins() -> Result<(), Box<dyn Error>> {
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
fn test_paths_resolve_daemon_binary_prefers_the_bundle() -> Result<(), Box<dyn Error>> {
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
fn test_paths_resolve_without_bundle_falls_back_to_the_exe() -> Result<(), Box<dyn Error>> {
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
fn test_paths_resolve_empty_env_falls_through_to_the_bundle() -> Result<(), Box<dyn Error>> {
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
fn test_paths_resolve_root_exe_falls_back_to_the_exe() {
    // Arrange — the filesystem root has no parent directory.
    let no_env = env(vec![]);
    let exe = Path::new("/");

    // Act
    let resolved = resolve_daemon_binary(exe, &no_env);

    // Assert
    assert_eq!(resolved, PathBuf::from("/"));
}

#[test]
fn test_paths_bundle_root_returns_the_app_ancestor() {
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
fn test_paths_bundle_root_without_a_parent_is_none() {
    // Act
    let bundle = bundle_root(Path::new("/"));

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_paths_bundle_root_without_a_file_name_is_none() {
    // Arrange — the `Contents` directory is the filesystem root.
    let binary = Path::new("/MacOS/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_paths_bundle_root_without_macos_is_none() {
    // Arrange — the parent directory is not named `MacOS`.
    let binary = Path::new("/opt/foo.app/Other/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_paths_bundle_root_without_contents_is_none() {
    // Arrange — the grandparent directory is not named `Contents`.
    let binary = Path::new("/opt/foo.app/MacOS/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_paths_bundle_root_with_a_missing_extension_is_none() {
    // Arrange — the bundle directory has no `.app` extension.
    let binary = Path::new("/opt/foo/Contents/MacOS/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}

#[test]
fn test_paths_bundle_root_with_a_non_app_extension_is_none() {
    // Arrange — the bundle directory ends in `.bin`.
    let binary = Path::new("/opt/foo.bin/Contents/MacOS/sagemcom-daemon");

    // Act
    let bundle = bundle_root(binary);

    // Assert
    assert_eq!(bundle, None);
}
