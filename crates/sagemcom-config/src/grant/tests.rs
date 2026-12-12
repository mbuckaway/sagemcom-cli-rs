// SPDX-License-Identifier: MIT

//! Unit tests for the Local Network grant record.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Config;
use crate::paths::Platform;
use tempfile::TempDir;

use super::{
    BUNDLE_ID, BundleIdentity, GrantError, GrantRecord, GrantStatus, RECORD_NAME, RecordError,
    bundle_identity, data_directory, evaluate, read_record_at, record_path,
};

/// Return the fixture bundle identity.
fn bundle() -> BundleIdentity {
    BundleIdentity {
        id: BUNDLE_ID.to_owned(),
        path: PathBuf::from("/opt/sagemcom/libexec/sagemcom/sagemcom-daemon.app"),
    }
}

/// Build one configuration whose socket sits beside `root`.
fn config(root: &Path) -> Config {
    let mut config = Config::default();
    config.control.socket_path = root.join("daemon.sock").to_string_lossy().into_owned();
    config
}

#[test]
fn test_grant_parse_reads_a_v1_record() {
    // Arrange
    let bytes = b"v1 42 ca.buckaway.sagemcom-daemon /opt/sagemcom-daemon.app\n";

    // Act
    let record = GrantRecord::parse(bytes);

    // Assert
    assert_eq!(
        record,
        Ok(GrantRecord {
            epoch_secs: 42,
            bundle_id: "ca.buckaway.sagemcom-daemon".to_owned(),
            bundle_path: PathBuf::from("/opt/sagemcom-daemon.app"),
        })
    );
}

#[test]
fn test_grant_parse_keeps_spaces_in_the_bundle_path() {
    // Arrange
    let bytes = b"v1 42 ca.buckaway.sagemcom-daemon /Applications/My App.app\n";

    // Act
    let record = GrantRecord::parse(bytes);

    // Assert
    assert_eq!(
        record.map(|parsed| parsed.bundle_path),
        Ok(PathBuf::from("/Applications/My App.app"))
    );
}

#[test]
fn test_grant_parse_rejects_another_version() {
    // Arrange
    let bytes = b"v2 42 ca.buckaway.sagemcom-daemon /opt/sagemcom-daemon.app\n";

    // Act
    let record = GrantRecord::parse(bytes);

    // Assert
    assert_eq!(record, Err(RecordError::Version));
}

#[test]
fn test_grant_parse_rejects_missing_fields() {
    // Arrange
    let bytes = b"v1 42 ca.buckaway.sagemcom-daemon\n";

    // Act
    let record = GrantRecord::parse(bytes);

    // Assert
    assert_eq!(record, Err(RecordError::Fields));
}

#[test]
fn test_grant_parse_rejects_an_empty_field() {
    // Arrange
    let bytes = b"v1 42  /opt/sagemcom-daemon.app\n";

    // Act
    let record = GrantRecord::parse(bytes);

    // Assert
    assert_eq!(record, Err(RecordError::Fields));
}

#[test]
fn test_grant_parse_rejects_a_bad_timestamp() {
    // Arrange
    let bytes = b"v1 soon ca.buckaway.sagemcom-daemon /opt/sagemcom-daemon.app\n";

    // Act
    let record = GrantRecord::parse(bytes);

    // Assert
    assert_eq!(record, Err(RecordError::Timestamp));
}

#[test]
fn test_grant_parse_rejects_non_utf8() {
    // Arrange
    let bytes = [0xff_u8, 0xfe];

    // Act
    let record = GrantRecord::parse(&bytes);

    // Assert
    assert_eq!(record, Err(RecordError::Utf8));
}

#[test]
fn test_grant_render_round_trips() {
    // Arrange
    let record = GrantRecord {
        epoch_secs: 1_700_000_000,
        bundle_id: BUNDLE_ID.to_owned(),
        bundle_path: PathBuf::from("/Applications/My App.app"),
    };

    // Act
    let rendered = record.render();
    let parsed = GrantRecord::parse(rendered.as_bytes());

    // Assert
    assert_eq!(parsed, Ok(record));
}

#[test]
fn test_grant_record_path_is_beside_the_socket() {
    // Act
    let path = record_path(Path::new("/tmp/sagemcom/daemon.sock"));

    // Assert
    assert_eq!(path, PathBuf::from("/tmp/sagemcom").join(RECORD_NAME));
}

#[test]
fn test_grant_data_directory_without_a_parent_is_the_current_dir() {
    // Act
    let directory = data_directory(Path::new("daemon.sock"));

    // Assert
    assert_eq!(directory, PathBuf::from("."));
}

#[test]
fn test_grant_read_record_absent_is_none() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let record = read_record_at(&dir.path().join("daemon.sock"));

    // Assert
    assert_eq!(record, Ok(None));
    Ok(())
}

#[test]
fn test_grant_read_record_directory_is_a_read_error() -> Result<(), Box<dyn Error>> {
    // Arrange — a directory occupies the record path.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    fs::create_dir(dir.path().join(RECORD_NAME))?;

    // Act
    let record = read_record_at(&socket);

    // Assert
    assert!(matches!(record, Err(GrantError::Read { .. })));
    Ok(())
}

#[test]
fn test_grant_bundle_identity_reads_the_env_override() {
    // Arrange
    let env = |name: &str| {
        (name == "SAGEMCOM_DAEMON_BINARY")
            .then(|| "/opt/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon".to_owned())
    };

    // Act
    let identity = bundle_identity(Path::new("/usr/local/bin/sagemcom-daemon"), &env);

    // Assert
    assert_eq!(
        identity,
        Some(BundleIdentity {
            id: BUNDLE_ID.to_owned(),
            path: PathBuf::from("/opt/sagemcom/sagemcom-daemon.app"),
        })
    );
}

#[test]
fn test_grant_bundle_identity_without_a_bundle_is_none() {
    // Arrange — a source build with no app bundle beside it.
    let env = |_name: &str| None;

    // Act
    let identity = bundle_identity(Path::new("/nonexistent/bin/sagemcom-daemon"), &env);

    // Assert
    assert_eq!(identity, None);
}

#[test]
fn test_grant_evaluate_matching_record_is_allowed() {
    // Arrange
    let bundle = bundle();
    let record = GrantRecord {
        epoch_secs: 1,
        bundle_id: bundle.id.clone(),
        bundle_path: bundle.path.clone(),
    };

    // Act
    let status = evaluate(
        &config(Path::new("/tmp/sagemcom")),
        Platform::MacOs,
        Some(&bundle),
        Some(record.render().as_bytes()),
    );

    // Assert
    assert_eq!(status, Ok(GrantStatus::Allowed));
}

#[test]
fn test_grant_evaluate_linux_is_not_required() {
    // Arrange — no bundle and no record on Linux.
    let status = evaluate(
        &config(Path::new("/tmp/sagemcom")),
        Platform::Linux,
        None,
        None,
    );

    // Act and assert
    assert_eq!(status, Ok(GrantStatus::NotRequired));
}

#[test]
fn test_grant_check_at_reads_the_record() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let bundle = bundle();
    let record = GrantRecord {
        epoch_secs: 1,
        bundle_id: bundle.id.clone(),
        bundle_path: bundle.path.clone(),
    };
    fs::write(record_path(&socket), record.render())?;

    // Act
    let status = super::check_at(&socket, &config(dir.path()), Platform::MacOs, Some(&bundle));

    // Assert
    assert_eq!(status, Ok(GrantStatus::Allowed));
    Ok(())
}
