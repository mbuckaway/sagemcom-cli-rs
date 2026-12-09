// SPDX-License-Identifier: MIT

//! Unit tests for the control socket lifecycle, the peer check and the error
//! envelope.
//!
//! Every test binds a `tempfile` path; no test touches the operator's default
//! socket.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;

use tempfile::TempDir;

use super::{ControlError, ErrorType, bind_with_home, error_body, peer_allowed};

/// Return a temporary directory that the daemon may use as a socket parent.
///
/// `TempDir::new` creates the directory with the process umask, so the test
/// narrows it to mode 0700 the way the daemon's bind would.
fn private_dir() -> TempDir {
    let dir = TempDir::new().expect("a temporary directory");
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))
        .expect("the parent mode is private");
    dir
}

/// Return the short socket path inside one temporary directory.
fn socket_path(dir: &TempDir) -> std::path::PathBuf {
    dir.path().join("control.sock")
}

/// Return the permission bits of one path.
fn mode_of(path: &std::path::Path) -> u32 {
    fs::metadata(path)
        .expect("the path has metadata")
        .permissions()
        .mode()
        & 0o777
}

#[tokio::test]
async fn test_control_parent_mode_rejects_group_access() {
    // Arrange — a parent that the group can enter is not private.
    let dir = private_dir();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o750))
        .expect("the parent mode is set");

    // Act
    let error = bind_with_home(&socket_path(&dir), None)
        .await
        .expect_err("a group-accessible parent is refused");

    // Assert
    assert!(
        matches!(error, ControlError::ParentNotPrivate { .. }),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn test_control_stale_socket_is_unlinked() {
    // Arrange — a socket that no process listens on any more.
    let dir = private_dir();
    let path = socket_path(&dir);
    {
        let stale = UnixListener::bind(&path).expect("the stale socket is bound");
        drop(stale);
    }
    assert!(path.exists(), "the stale socket file stays behind");

    // Act
    let bound = bind_with_home(&path, None)
        .await
        .expect("a stale socket is replaced");

    // Assert — the stale file is gone, the new socket is private and ours.
    assert_eq!(mode_of(&path), 0o600);
    assert_eq!(bound.path(), path);
    bound.unlink_if_ours().expect("the bound socket is removed");
    assert!(!path.exists(), "the shutdown unlink removes the socket");
}

#[tokio::test]
async fn test_control_live_socket_is_refused() {
    // Arrange — a listener that is still accepting connections.
    let dir = private_dir();
    let path = socket_path(&dir);
    let live = UnixListener::bind(&path).expect("the live socket is bound");

    // Act
    let error = bind_with_home(&path, None)
        .await
        .expect_err("a live socket is refused");

    // Assert — the live socket is never unlinked.
    assert!(
        matches!(error, ControlError::LiveSocket { .. }),
        "unexpected error: {error}"
    );
    assert!(path.exists(), "a live socket must survive the refusal");
    drop(live);
}

#[tokio::test]
async fn test_control_non_socket_path_is_refused() {
    // Arrange — a regular file at the configured path.
    let dir = private_dir();
    let path = socket_path(&dir);
    fs::write(&path, b"not a socket").expect("the file is written");

    // Act
    let error = bind_with_home(&path, None)
        .await
        .expect_err("a non-socket path is refused");

    // Assert — the file is neither unlinked nor overwritten.
    assert!(
        matches!(error, ControlError::NotASocket { .. }),
        "unexpected error: {error}"
    );
    assert_eq!(
        fs::read(&path).expect("the file still exists"),
        b"not a socket"
    );
}

#[test]
fn test_peer_allowed_accepts_same_uid() {
    // Arrange and act
    let allowed = peer_allowed(Some(501), 501);

    // Assert — the daemon's own uid may use the socket.
    assert!(allowed);
}

#[test]
fn test_peer_allowed_rejects_mismatch() {
    // Arrange — a foreign uid and an unreadable credential.
    // Act and assert — neither may use the socket.
    assert!(!peer_allowed(Some(502), 501));
    assert!(!peer_allowed(None, 501));
}

#[test]
fn test_control_error_body() {
    // Arrange — a validation error that names its field.
    // Act
    let body = error_body(
        ErrorType::Validation,
        "daemon.interval_secs must be > 0",
        Some("daemon.interval_secs"),
    );

    // Assert — the exact bytes of the documented envelope.
    assert_eq!(
        body.as_bytes(),
        br#"{"error":{"type":"validation","message":"daemon.interval_secs must be > 0","field":"daemon.interval_secs"}}"#
    );
}

#[test]
fn test_control_error_body_escapes_non_ascii() {
    // Arrange — a message with a Latin-1 scalar and an astral scalar.
    // Act
    let body = error_body(ErrorType::Internal, "café 😀", None);

    // Assert — ASCII escaping with lower-case hex and a surrogate pair.
    assert_eq!(
        body.as_bytes(),
        br#"{"error":{"type":"internal","message":"caf\u00e9 \ud83d\ude00"}}"#
    );
}

#[tokio::test]
async fn test_control_creates_a_private_parent() {
    // Arrange — a parent directory that does not exist yet.
    let dir = private_dir();
    let parent = dir.path().join("private");

    // Act
    let bound = bind_with_home(&parent.join("control.sock"), None)
        .await
        .expect("a missing parent is created");

    // Assert — the created parent is private and the socket is private.
    assert_eq!(mode_of(&parent), 0o700);
    assert_eq!(mode_of(bound.path()), 0o600);
}

#[tokio::test]
async fn test_control_overlong_path_is_refused() {
    // Arrange — a file name that pushes the path past the platform ceiling.
    let dir = private_dir();
    let path = dir.path().join("a".repeat(200));

    // Act
    let error = bind_with_home(&path, None)
        .await
        .expect_err("an over-long path is refused");

    // Assert
    assert!(
        matches!(error, ControlError::PathTooLong { .. }),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn test_control_unlink_keeps_a_foreign_socket() {
    // Arrange — two binds of the same path, and the first file removed.
    let dir = private_dir();
    let path = socket_path(&dir);
    let first = bind_with_home(&path, None)
        .await
        .expect("the first bind succeeds");
    fs::remove_file(&path).expect("the first socket file is removed");
    first
        .unlink_if_ours()
        .expect("an absent path is not an error");
    let second = bind_with_home(&path, None)
        .await
        .expect("the second bind succeeds");

    // Act — the first handle tries to unlink a socket it does not own.
    first
        .unlink_if_ours()
        .expect("a foreign inode is left alone");

    // Assert — only the second handle removes the path.
    assert!(path.exists(), "a foreign socket must survive the unlink");
    second
        .unlink_if_ours()
        .expect("the second socket is removed");
    assert!(!path.exists());
}

#[tokio::test]
async fn test_control_unreadable_home_is_refused() {
    // Arrange — a home directory that cannot be read for the owner anchor.
    let dir = private_dir();
    let home = dir.path().join("missing-home");
    let path = socket_path(&dir);

    // Act
    let error = bind_with_home(&path, Some(&home))
        .await
        .expect_err("an unreadable home refuses the bind");

    // Assert
    assert!(
        matches!(error, ControlError::Home { .. }),
        "unexpected error: {error}"
    );
}
