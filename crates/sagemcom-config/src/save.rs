// SPDX-License-Identifier: MIT

//! Write one file atomically, with a private file mode and a private parent.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Set the mode of one saved file.
const FILE_MODE: u32 = 0o600;
/// Set the mode of one directory that this module creates.
const DIRECTORY_MODE: u32 = 0o700;
/// Set the number of temporary names that one save tries before it fails.
const TEMP_ATTEMPTS: u64 = 8;
/// Name the temporary file when the target has no file name.
const FALLBACK_NAME: &str = "config";

/// Count the temporary files this process created, so two writes do not collide.
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Report a file that cannot be saved.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// Report a parent directory that cannot be created.
    #[error("cannot create the directory {path}: {source}")]
    CreateDirectory {
        /// Set the directory path.
        path: PathBuf,
        /// Set the operating-system error.
        source: std::io::Error,
    },
    /// Report a temporary file that cannot be written.
    #[error("cannot write the temporary file {path}: {source}")]
    WriteTemporary {
        /// Set the temporary file path.
        path: PathBuf,
        /// Set the operating-system error.
        source: std::io::Error,
    },
    /// Report a temporary file that cannot be flushed to disk.
    #[error("cannot sync the temporary file {path}: {source}")]
    SyncTemporary {
        /// Set the temporary file path.
        path: PathBuf,
        /// Set the operating-system error.
        source: std::io::Error,
    },
    /// Report a target that cannot be replaced.
    #[error("cannot replace {path}: {source}")]
    Replace {
        /// Set the target path.
        path: PathBuf,
        /// Set the operating-system error.
        source: std::io::Error,
    },
    /// Report a directory that cannot be flushed to disk.
    #[error("cannot sync the directory {path}: {source}")]
    SyncDirectory {
        /// Set the directory path.
        path: PathBuf,
        /// Set the operating-system error.
        source: std::io::Error,
    },
    /// Report that no temporary name is free.
    #[error("cannot create a temporary file in {path}")]
    NoTemporaryName {
        /// Set the directory that holds the target.
        path: PathBuf,
    },
}

/// Write one file atomically.
///
/// The parent directory is created with mode 0700 when it is missing, and an
/// existing directory keeps its mode. The contents go to a temporary file in
/// the same directory with mode 0600 at creation, and the file is flushed,
/// renamed over the target and then synced with its directory. A failure
/// removes the temporary file and leaves the target unchanged.
///
/// # Errors
///
/// Return [`SaveError`] when the parent cannot be created, the temporary file
/// cannot be written or flushed, the target cannot be replaced, or the
/// directory cannot be flushed to disk.
pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<(), SaveError> {
    let parent = parent_directory(path);
    DirBuilder::new()
        .recursive(true)
        .mode(DIRECTORY_MODE)
        .create(&parent)
        .map_err(|source| SaveError::CreateDirectory {
            path: parent.clone(),
            source,
        })?;
    let temporary = write_temporary(&parent, path, contents)?;
    if let Err(source) = fs::rename(&temporary, path) {
        remove_temp(&temporary);
        return Err(SaveError::Replace {
            path: path.to_path_buf(),
            source,
        });
    }
    sync_directory(&parent)
}

/// Write one temporary file beside the target and return its path.
fn write_temporary(parent: &Path, path: &Path, contents: &[u8]) -> Result<PathBuf, SaveError> {
    let name = file_name(path);
    for _attempt in 0..TEMP_ATTEMPTS {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::SeqCst);
        let candidate = parent.join(temp_name(&name, sequence));
        match open_new(&candidate) {
            Ok(mut file) => {
                if let Err(error) = flush_and_sync(&candidate, &mut file, contents) {
                    remove_temp(&candidate);
                    return Err(error);
                }
                return Ok(candidate);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(source) => {
                return Err(SaveError::WriteTemporary {
                    path: candidate,
                    source,
                });
            }
        }
    }
    Err(SaveError::NoTemporaryName {
        path: parent.to_path_buf(),
    })
}

/// Open one new temporary file with mode 0600.
fn open_new(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .open(path)
}

/// Write one temporary file and flush it to disk.
fn flush_and_sync(path: &Path, file: &mut File, contents: &[u8]) -> Result<(), SaveError> {
    file.write_all(contents)
        .map_err(|source| SaveError::WriteTemporary {
            path: path.to_path_buf(),
            source,
        })?;
    file.sync_all().map_err(|source| SaveError::SyncTemporary {
        path: path.to_path_buf(),
        source,
    })
}

/// Flush one directory entry to disk.
fn sync_directory(path: &Path) -> Result<(), SaveError> {
    File::open(path)
        .and_then(|directory| directory.sync_all())
        .map_err(|source| SaveError::SyncDirectory {
            path: path.to_path_buf(),
            source,
        })
}

/// Remove one temporary file after a failed write.
///
/// The caller reports the write failure that made the cleanup necessary, so a
/// failed removal only leaves a stray temporary file behind and is ignored.
fn remove_temp(path: &Path) {
    let _ = fs::remove_file(path);
}

/// Return the directory that holds the target.
fn parent_directory(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// Return the target file name, or the fallback when there is none.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || FALLBACK_NAME.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Return one temporary file name for the target name and sequence.
fn temp_name(name: &str, sequence: u64) -> String {
    format!(".{name}.{}.{sequence}.tmp", std::process::id())
}

#[cfg(test)]
mod tests;
