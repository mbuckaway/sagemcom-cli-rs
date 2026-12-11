// SPDX-License-Identifier: MIT

//! Tee the process log to stdout and one size-based rotating file.
//!
//! [`LogSink`] is the `tracing-subscriber` writer. It always writes to stdout
//! and, when a log file is enabled, appends to the current file. The file
//! rotates at [`DEFAULT_MAX_BYTES`] and keeps [`DEFAULT_MAX_FILES`] files: the
//! current `sagemcom-daemon.log` plus `sagemcom-daemon.log.1` to `.4`.
//!
//! The path resolves in this order: the `--log-file` flag, the
//! [`LOG_FILE_ENV`] variable, then the platform default. macOS defaults to
//! `~/Library/Logs/sagemcom-daemon.log`; Linux keeps journald and writes no
//! file (`DESIGN.md` §14).

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use tracing_subscriber::fmt::MakeWriter;

use crate::config::{self, Platform};

/// Set the default rotation threshold of one log file.
pub const DEFAULT_MAX_BYTES: u64 = 10 * 1024 * 1024;
/// Set the default number of log files, the current file plus four rotations.
pub const DEFAULT_MAX_FILES: usize = 5;
/// Set the environment variable that selects the log file.
pub const LOG_FILE_ENV: &str = "SAGEMCOM_LOG_FILE";
/// Set the mode of the log file.
const FILE_MODE: u32 = 0o600;
/// Set the mode of the log file's parent directory.
const DIR_MODE: u32 = 0o700;
/// Set the macOS log path below the home directory.
const MACOS_LOG_SUFFIX: &str = "Library/Logs/sagemcom-daemon.log";

/// Hold the open file, its path and the bytes already written.
#[derive(Debug)]
struct State {
    /// Append each record here.
    file: File,
    /// Set the path of the current file.
    path: PathBuf,
    /// Count the bytes in the current file.
    len: u64,
}

impl State {
    /// Move the current file to `.1` and open a fresh current file.
    ///
    /// The oldest file is removed, each rotation moves up by one suffix, and
    /// the current file becomes `.1`. With one file, the current file is
    /// truncated instead.
    fn rotate(&mut self, max_files: usize) -> io::Result<()> {
        if max_files <= 1 {
            self.file = open_private(&self.path, true)?;
            self.len = 0;
            return Ok(());
        }
        remove_if_exists(&rotated_path(&self.path, max_files - 1))?;
        for index in (1..max_files - 1).rev() {
            rename_if_exists(
                &rotated_path(&self.path, index),
                &rotated_path(&self.path, index + 1),
            )?;
        }
        rename_if_exists(&self.path, &rotated_path(&self.path, 1))?;
        self.file = open_private(&self.path, true)?;
        self.len = 0;
        Ok(())
    }
}

/// Tee each event to stdout and one rotating file.
#[derive(Debug)]
pub struct LogSink {
    /// Hold the file state, or `None` when the sink writes stdout only.
    state: Option<Mutex<State>>,
    /// Set the rotation threshold in bytes.
    max_bytes: u64,
    /// Set the number of files that rotation keeps.
    max_files: usize,
}

impl LogSink {
    /// Build the sink from the CLI flag, the environment and the platform.
    ///
    /// The CLI flag wins, then [`LOG_FILE_ENV`], then the macOS default. Linux
    /// writes no file unless one is set. An open failure writes a warning to
    /// stderr and leaves a stdout-only sink, so a bad path never stops the
    /// daemon.
    #[must_use]
    pub fn from_cli(cli: Option<&Path>, env: &dyn Fn(&str) -> Option<String>) -> Self {
        let path = resolve_log_path(cli, env, config::current_platform());
        match Self::new(path, DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES) {
            Ok(sink) => sink,
            Err(error) => {
                let mut stderr = io::stderr().lock();
                let _ = writeln!(stderr, "warning: cannot open the log file: {error}");
                Self::disabled()
            }
        }
    }

    /// Open the current log file and return the sink.
    ///
    /// A `path` of `None` returns a stdout-only sink. Any other path is opened
    /// with mode `0600`; an existing file is appended to and its length counts
    /// toward the next rotation.
    ///
    /// # Errors
    ///
    /// Return [`io::ErrorKind::InvalidInput`] when `max_files` is zero, and the
    /// operating-system error when the file cannot be opened, its mode cannot
    /// be set, or its metadata cannot be read.
    pub fn new(path: Option<PathBuf>, max_bytes: u64, max_files: usize) -> io::Result<Self> {
        if max_files == 0 {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "max_files must be at least 1",
            ));
        }
        let state = match path {
            Some(path) => {
                // A fresh HOME has no `Library/Logs`, so the open would fail
                // ENOENT and the sink would silently degrade to stdout only.
                // A create failure is not fatal on its own: the open below
                // reports the real error when the path stays unusable.
                let _ = create_parent(&path);
                let file = open_private(&path, false)?;
                let len = file.metadata()?.len();
                Some(Mutex::new(State { file, path, len }))
            }
            None => None,
        };
        Ok(Self {
            state,
            max_bytes,
            max_files,
        })
    }

    /// Return a sink that writes stdout only.
    fn disabled() -> Self {
        Self {
            state: None,
            max_bytes: DEFAULT_MAX_BYTES,
            max_files: DEFAULT_MAX_FILES,
        }
    }

    /// Rotate when the record would cross the threshold, then append it.
    fn append(&self, buffer: &[u8]) -> io::Result<()> {
        let Some(state) = &self.state else {
            return Ok(());
        };
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        let size = u64::try_from(buffer.len()).unwrap_or(u64::MAX);
        if state.len.saturating_add(size) > self.max_bytes {
            state.rotate(self.max_files)?;
        }
        if let Err(error) = state.file.write_all(buffer) {
            // A partial write leaves the byte count wrong, so count what is
            // actually on disk before reporting the failure.
            if let Ok(metadata) = state.file.metadata() {
                state.len = metadata.len();
            }
            return Err(error);
        }
        state.len = state.len.saturating_add(size);
        Ok(())
    }

    /// Flush the current file when one is enabled.
    fn flush_file(&self) -> io::Result<()> {
        let Some(state) = &self.state else {
            return Ok(());
        };
        state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .file
            .flush()
    }
}

/// Write one formatted event to the sink and stdout.
#[derive(Debug)]
pub struct LogWriter<'a> {
    /// Set the sink that owns the rotating file.
    sink: &'a LogSink,
}

impl LogWriter<'_> {
    /// Write one event to stdout, then append it to the file.
    ///
    /// The stdout copy never depends on the file, so it is written first. A
    /// file failure is reported on stderr without failing the event, because
    /// the event already reached the other sink.
    fn write_event(
        stdout: &mut dyn Write,
        file: impl FnOnce(&[u8]) -> io::Result<()>,
        buffer: &[u8],
    ) -> io::Result<usize> {
        stdout.write_all(buffer)?;
        stdout.flush()?;
        if let Err(error) = file(buffer) {
            let mut stderr = io::stderr().lock();
            let _ = writeln!(stderr, "warning: cannot write the log file: {error}");
        }
        Ok(buffer.len())
    }
}

impl Write for LogWriter<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let mut stdout = io::stdout().lock();
        Self::write_event(&mut stdout, |bytes| self.sink.append(bytes), buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.sink.flush_file()?;
        io::stdout().lock().flush()
    }
}

impl<'a> MakeWriter<'a> for LogSink {
    type Writer = LogWriter<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        LogWriter { sink: self }
    }
}

/// Return the log path for the CLI flag, the environment and the platform.
pub(crate) fn resolve_log_path(
    cli: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
    platform: Platform,
) -> Option<PathBuf> {
    if let Some(path) = cli {
        return Some(path.to_path_buf());
    }
    if let Some(path) = env(LOG_FILE_ENV).filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    match platform {
        Platform::MacOs => config::home_path(env).map(|home| home.join(MACOS_LOG_SUFFIX)),
        Platform::Linux => None,
    }
}

/// Create the parent directory of one log file with mode `0700`.
///
/// The recursive builder leaves an existing directory untouched, so only the
/// missing components that a fresh HOME lacks are created.
fn create_parent(path: &Path) -> io::Result<()> {
    let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    else {
        return Ok(());
    };
    DirBuilder::new()
        .recursive(true)
        .mode(DIR_MODE)
        .create(parent)
}

/// Open one log file with mode `0600`, appending or truncating it.
fn open_private(path: &Path, truncate: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).mode(FILE_MODE);
    if truncate {
        options.write(true).truncate(true);
    } else {
        options.append(true);
    }
    let file = options.open(path)?;
    file.set_permissions(fs::Permissions::from_mode(FILE_MODE))?;
    Ok(file)
}

/// Return the path of one rotation, such as `sagemcom-daemon.log.1`.
fn rotated_path(path: &Path, index: usize) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

/// Remove one file and treat an absent file as success.
fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Rename one file and treat an absent source as success.
fn rename_if_exists(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests;
