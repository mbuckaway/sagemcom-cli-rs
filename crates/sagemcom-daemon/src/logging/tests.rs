// SPDX-License-Identifier: MIT

use std::error::Error;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sagemcom_config::paths::Platform;
use tempfile::TempDir;
use tracing_subscriber::fmt::MakeWriter;

use super::{
    DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES, LOG_FILE_ENV, LogSink, LogWriter, resolve_log_path,
};

/// Return no environment value.
fn no_env(_key: &str) -> Option<String> {
    None
}

/// Build an environment lookup from one explicit table.
fn env(pairs: Vec<(&'static str, String)>) -> impl Fn(&str) -> Option<String> {
    move |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.clone())
    }
}

/// Write one event through the sink.
fn append(sink: &LogSink, bytes: &[u8]) -> io::Result<()> {
    let mut writer = sink.make_writer();
    writer.write_all(bytes)?;
    writer.flush()
}

/// Return the permission bits of one path.
fn mode(path: &Path) -> io::Result<u32> {
    Ok(fs::metadata(path)?.permissions().mode() & 0o777)
}

/// Return the entry names of one directory, sorted.
fn names(directory: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

/// Return the rotation path for one index.
fn rotated(path: &Path, index: usize) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

/// Build one sink over a fresh file in a temporary directory.
fn sink(dir: &TempDir, max_bytes: u64, max_files: usize) -> io::Result<(PathBuf, LogSink)> {
    let path = dir.path().join("sagemcom-daemon.log");
    let sink = LogSink::new(Some(path.clone()), max_bytes, max_files)?;
    Ok((path, sink))
}

#[test]
fn test_log_sink_defaults_match_the_design() {
    // Act
    let defaults = (DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES);

    // Assert
    assert_eq!(defaults, (10 * 1024 * 1024, 5));
}

#[test]
fn test_log_sink_write_below_limit_keeps_one_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (path, sink) = sink(&dir, 10, 3)?;

    // Act
    append(&sink, b"hello")?;

    // Assert
    assert_eq!(fs::read_to_string(&path)?, "hello");
    assert_eq!(names(dir.path())?, vec!["sagemcom-daemon.log"]);
    Ok(())
}

#[test]
fn test_log_sink_write_exactly_at_limit_does_not_rotate() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (path, sink) = sink(&dir, 10, 3)?;

    // Act
    append(&sink, b"12345")?;
    append(&sink, b"67890")?;

    // Assert
    assert_eq!(fs::read_to_string(&path)?, "1234567890");
    assert_eq!(names(dir.path())?, vec!["sagemcom-daemon.log"]);
    Ok(())
}

#[test]
fn test_log_sink_write_over_limit_rotates_first() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (path, sink) = sink(&dir, 10, 3)?;

    // Act
    append(&sink, b"1234567890")?;
    append(&sink, b"x")?;

    // Assert
    assert_eq!(fs::read_to_string(&path)?, "x");
    assert_eq!(fs::read_to_string(rotated(&path, 1))?, "1234567890");
    Ok(())
}

#[test]
fn test_log_sink_repeated_rotation_keeps_max_files() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (path, sink) = sink(&dir, 4, 3)?;

    // Act
    append(&sink, b"aaaa")?;
    append(&sink, b"bbbb")?;
    append(&sink, b"cccc")?;
    append(&sink, b"dddd")?;

    // Assert — three files remain and the oldest record is gone.
    assert_eq!(
        names(dir.path())?,
        vec![
            "sagemcom-daemon.log",
            "sagemcom-daemon.log.1",
            "sagemcom-daemon.log.2",
        ]
    );
    assert_eq!(fs::read_to_string(&path)?, "dddd");
    assert_eq!(fs::read_to_string(rotated(&path, 1))?, "cccc");
    assert_eq!(fs::read_to_string(rotated(&path, 2))?, "bbbb");
    assert!(!rotated(&path, 3).exists());
    Ok(())
}

#[test]
fn test_log_sink_single_file_truncates_on_rotation() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (path, sink) = sink(&dir, 4, 1)?;

    // Act
    append(&sink, b"aaaa")?;
    append(&sink, b"bb")?;

    // Assert
    assert_eq!(fs::read_to_string(&path)?, "bb");
    assert_eq!(names(dir.path())?, vec!["sagemcom-daemon.log"]);
    Ok(())
}

#[test]
fn test_log_sink_file_mode_is_0600() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let (path, _sink) = sink(&dir, 10, 3)?;

    // Assert
    assert_eq!(mode(&path)?, 0o600);
    Ok(())
}

#[test]
fn test_log_sink_existing_file_mode_is_reset_to_0600() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("sagemcom-daemon.log");
    fs::write(&path, "")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;

    // Act
    let _sink = LogSink::new(Some(path.clone()), 10, 3)?;

    // Assert
    assert_eq!(mode(&path)?, 0o600);
    Ok(())
}

#[test]
fn test_log_sink_existing_file_length_counts_toward_rotation() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("sagemcom-daemon.log");
    fs::write(&path, "12345")?;
    let sink = LogSink::new(Some(path.clone()), 10, 3)?;

    // Act
    append(&sink, b"678901")?;

    // Assert
    assert_eq!(fs::read_to_string(&path)?, "678901");
    assert_eq!(fs::read_to_string(rotated(&path, 1))?, "12345");
    Ok(())
}

#[test]
fn test_log_sink_disabled_writes_without_creating_a_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let sink = LogSink::new(None, 10, 3)?;

    // Act
    append(&sink, b"hello")?;

    // Assert
    assert_eq!(names(dir.path())?, Vec::<String>::new());
    Ok(())
}

#[test]
fn test_log_sink_open_failure_returns_an_error() -> Result<(), Box<dyn Error>> {
    // Arrange — a regular file stands where a directory must be.
    let dir = TempDir::new()?;
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "not a directory")?;
    let path = blocker.join("sagemcom-daemon.log");

    // Act
    let error = LogSink::new(Some(path), 10, 3).expect_err("the open must fail");

    // Assert
    assert_eq!(error.kind(), io::ErrorKind::NotADirectory);
    Ok(())
}

#[test]
fn test_log_sink_zero_max_files_is_rejected() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("sagemcom-daemon.log");

    // Act
    let error = LogSink::new(Some(path), 10, 0).expect_err("zero files is invalid");

    // Assert
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    Ok(())
}

#[test]
fn test_log_sink_from_cli_writes_the_requested_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("sagemcom-daemon.log");

    // Act
    let sink = LogSink::from_cli(Some(&path), &no_env);
    append(&sink, b"hello")?;

    // Assert
    assert_eq!(fs::read_to_string(&path)?, "hello");
    Ok(())
}

#[test]
fn test_log_sink_from_cli_open_failure_degrades_to_stdout() -> Result<(), Box<dyn Error>> {
    // Arrange — a regular file stands where a directory must be.
    let dir = TempDir::new()?;
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "not a directory")?;
    let path = blocker.join("sagemcom-daemon.log");

    // Act
    let sink = LogSink::from_cli(Some(&path), &no_env);
    append(&sink, b"hello")?;

    // Assert
    assert!(!path.exists());
    Ok(())
}

#[test]
fn test_log_sink_new_creates_a_missing_parent_directory() -> Result<(), Box<dyn Error>> {
    // Arrange — the parent directory does not exist yet.
    let dir = TempDir::new()?;
    let path = dir.path().join("Library/Logs/sagemcom-daemon.log");

    // Act
    let sink = LogSink::new(Some(path.clone()), 10, 3)?;
    append(&sink, b"hello")?;

    // Assert
    assert_eq!(fs::read_to_string(&path)?, "hello");
    assert_eq!(
        mode(path.parent().expect("the log path has a parent"))?,
        0o700
    );
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn test_log_sink_from_cli_creates_the_macos_default_parent() -> Result<(), Box<dyn Error>> {
    // Arrange — a fresh HOME without `Library/Logs`.
    let dir = TempDir::new()?;
    let home = dir.path();
    let env = env(vec![("HOME", home.to_string_lossy().into_owned())]);
    let path = home.join("Library/Logs/sagemcom-daemon.log");

    // Act
    let sink = LogSink::from_cli(None, &env);
    append(&sink, b"hello")?;

    // Assert — the default file exists and received the event.
    assert_eq!(fs::read_to_string(&path)?, "hello");
    assert_eq!(
        mode(path.parent().expect("the log path has a parent"))?,
        0o700
    );
    Ok(())
}

#[test]
fn test_log_sink_failing_file_still_writes_stdout() -> Result<(), Box<dyn Error>> {
    // Arrange
    let mut stdout = Vec::new();

    // Act — the file append fails after the stdout copy.
    let written = LogWriter::write_event(
        &mut stdout,
        |_buffer| Err(io::Error::other("the disk is full")),
        b"event",
    )?;

    // Assert — the event reached stdout despite the file failure.
    assert_eq!(written, b"event".len());
    assert_eq!(stdout, b"event");
    Ok(())
}

#[test]
fn test_log_sink_resolve_prefers_the_cli_path() {
    // Arrange
    let env = env(vec![(LOG_FILE_ENV, "/from/env.log".to_owned())]);

    // Act
    let result = resolve_log_path(Some(Path::new("/from/cli.log")), &env, Platform::Linux);

    // Assert
    assert_eq!(result, Some(PathBuf::from("/from/cli.log")));
}

#[test]
fn test_log_sink_resolve_uses_the_env_fallback() {
    // Arrange
    let env = env(vec![(LOG_FILE_ENV, "/from/env.log".to_owned())]);

    // Act
    let result = resolve_log_path(None, &env, Platform::Linux);

    // Assert
    assert_eq!(result, Some(PathBuf::from("/from/env.log")));
}

#[test]
fn test_log_sink_resolve_ignores_an_empty_env_value() {
    // Arrange
    let env = env(vec![
        ("HOME", "/Users/operator".to_owned()),
        (LOG_FILE_ENV, String::new()),
    ]);

    // Act
    let result = resolve_log_path(None, &env, Platform::MacOs);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from(
            "/Users/operator/Library/Logs/sagemcom-daemon.log"
        ))
    );
}

#[test]
fn test_log_sink_resolve_macos_defaults_to_library_logs() {
    // Arrange
    let env = env(vec![("HOME", "/Users/operator".to_owned())]);

    // Act
    let result = resolve_log_path(None, &env, Platform::MacOs);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from(
            "/Users/operator/Library/Logs/sagemcom-daemon.log"
        ))
    );
}

#[test]
fn test_log_sink_resolve_macos_without_home_is_disabled() {
    // Act
    let result = resolve_log_path(None, &no_env, Platform::MacOs);

    // Assert
    assert_eq!(result, None);
}

#[test]
fn test_log_sink_resolve_linux_default_is_disabled() {
    // Act
    let result = resolve_log_path(None, &no_env, Platform::Linux);

    // Assert
    assert_eq!(result, None);
}
