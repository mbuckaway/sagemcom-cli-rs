// SPDX-License-Identifier: MIT

//! Unit tests for the atomic file write.

use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::{SaveError, file_name, parent_directory, write_atomic};

/// Return the sorted names of the entries in one directory.
fn directory_names(path: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(path)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

/// Give one directory the 0700 mode that the tests need back after a failure.
fn restore_private_mode(path: &Path) -> Result<(), Box<dyn Error>> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

#[test]
fn test_save_write_atomic_sets_file_mode_0600() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("config.toml");

    // Act
    write_atomic(&path, b"port = 8080\n")?;

    // Assert
    assert_eq!(fs::read(&path)?, b"port = 8080\n");
    let mode = fs::metadata(&path)?.permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    Ok(())
}

#[test]
fn test_save_write_atomic_creates_missing_parent_0700() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("state/sagemcom/config.toml");

    // Act
    write_atomic(&path, b"port = 8080\n")?;

    // Assert
    let parent = path.parent().ok_or("the path has a parent")?;
    let mode = fs::metadata(parent)?.permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    assert_eq!(fs::read(&path)?, b"port = 8080\n");
    Ok(())
}

#[test]
fn test_save_write_atomic_leaves_existing_parent_mode_unchanged() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let parent = dir.path().join("existing");
    fs::create_dir(&parent)?;
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755))?;
    let path = parent.join("config.toml");

    // Act
    write_atomic(&path, b"port = 8080\n")?;

    // Assert
    let mode = fs::metadata(&parent)?.permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);
    Ok(())
}

#[test]
fn test_save_write_atomic_failed_write_keeps_original_bytes() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("config.toml");
    fs::write(&path, b"original")?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500))?;

    // Act
    let result = write_atomic(&path, b"replacement");
    restore_private_mode(dir.path())?;

    // Assert
    assert!(matches!(result, Err(SaveError::WriteTemporary { .. })));
    assert_eq!(fs::read(&path)?, b"original");
    assert_eq!(directory_names(dir.path())?, vec!["config.toml"]);
    Ok(())
}

#[test]
fn test_save_write_atomic_rename_failure_removes_temp() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let target = dir.path().join("target");
    fs::create_dir(&target)?;

    // Act
    let result = write_atomic(&target, b"replacement");

    // Assert
    assert!(matches!(result, Err(SaveError::Replace { .. })));
    assert!(target.is_dir());
    assert_eq!(directory_names(dir.path())?, vec!["target"]);
    Ok(())
}

#[test]
fn test_save_write_atomic_file_parent_creates_directory_error() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, b"not a directory")?;
    let path = blocker.join("config.toml");

    // Act
    let result = write_atomic(&path, b"replacement");

    // Assert
    assert!(matches!(result, Err(SaveError::CreateDirectory { .. })));
    assert_eq!(fs::read(&blocker)?, b"not a directory");
    Ok(())
}

#[test]
fn test_save_parent_directory_relative_name_returns_current_directory() {
    // Act
    let parent = parent_directory(Path::new("config.toml"));

    // Assert
    assert_eq!(parent, PathBuf::from("."));
}

#[test]
fn test_save_parent_directory_absolute_path_returns_parent() {
    // Act
    let parent = parent_directory(Path::new("/etc/sagemcom/config.toml"));

    // Assert
    assert_eq!(parent, PathBuf::from("/etc/sagemcom"));
}

#[test]
fn test_save_parent_directory_root_returns_current_directory() {
    // Act
    let parent = parent_directory(Path::new("/"));

    // Assert
    assert_eq!(parent, PathBuf::from("."));
}

#[test]
fn test_save_file_name_without_a_name_uses_the_fallback() {
    // Act
    let name = file_name(Path::new("/"));

    // Assert
    assert_eq!(name, "config");
}
