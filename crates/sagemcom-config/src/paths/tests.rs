// SPDX-License-Identifier: MIT

//! Unit tests for the platform default paths.

use std::path::{Path, PathBuf};

use super::{MAX_SOCKET_PATH, Platform, default_log_path, default_socket_path};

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
