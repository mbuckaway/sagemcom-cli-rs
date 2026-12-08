// SPDX-License-Identifier: MIT

//! Persist one legacy session in the XDG cache directory.
//!
//! The directory is `$XDG_CACHE_HOME/sagemcom` or `~/.cache/sagemcom`. A random
//! 32-byte key in `cache.key` (mode 0600) names each session file with
//! `HMAC-SHA512(key, base_url|user|sha512(password))[..16]` and `.json`
//! (`DESIGN.md` §12.7, ADR-010, RD-2). A missing or unreadable key, or a key or
//! session file that a group or other user can read, disables the cache for the
//! run with a warning; it never fails the command.

use std::fmt;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use hmac::{Hmac, Mac};
use rand::RngCore as _;
use sagemcom_api::{SessionState, sha512_hex};
use serde::{Deserialize, Serialize};
use sha2::Sha512;

use crate::config;

/// Set the cache directory name under the XDG root.
const CACHE_DIR_NAME: &str = "sagemcom";
/// Set the file name of the random cache key.
const KEY_FILE_NAME: &str = "cache.key";
/// Set the key length in bytes.
const KEY_LEN: usize = 32;
/// Set the key file mode.
const KEY_MODE: u32 = 0o600;
/// Set the session file mode.
const FILE_MODE: u32 = 0o600;
/// Set the number of hex characters kept from the HMAC digest.
const FILE_NAME_HEX_LEN: usize = 16;
/// Set the session file suffix.
const FILE_SUFFIX: &str = ".json";
/// Set the fallback name when the path has no usable file name.
const FALLBACK_FILE_NAME: &str = "session";
/// Set the number of random bytes in a temporary file name.
const TEMP_SUFFIX_LEN: usize = 8;
/// Set the warning prefix of a disabled cache.
const WARNING_PREFIX: &str = "session cache disabled";

/// Name the HMAC type used to derive the session file name.
type HmacSha512 = Hmac<Sha512>;

/// Identify one cached session by base URL, user and password.
///
/// `Debug` prints the password as `<redacted>`.
#[derive(Clone, PartialEq, Eq)]
pub struct CacheIdentity {
    /// Set the base URL of the modem.
    pub base_url: String,
    /// Set the login user.
    pub user: String,
    /// Set the login password; never printed by `Debug`.
    pub password: String,
}

impl fmt::Debug for CacheIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CacheIdentity")
            .field("base_url", &self.base_url)
            .field("user", &self.user)
            .field("password", &"<redacted>")
            .finish()
    }
}

impl CacheIdentity {
    /// Return the HMAC message for this identity.
    fn cache_message(&self) -> String {
        format!(
            "{}|{}|{}",
            self.base_url,
            self.user,
            sha512_hex(&self.password)
        )
    }
}

/// Hold one cached session and the time it was written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedSession {
    /// Hold the session fields, flattened into the file object.
    #[serde(flatten)]
    pub state: SessionState,
    /// Set the write time in seconds since the Unix epoch.
    pub created: f64,
}

/// Hold the path of one session cache file.
#[derive(Debug, Clone)]
pub struct SessionCache {
    path: PathBuf,
}

impl SessionCache {
    /// Return the session file path.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Read the cached session.
    ///
    /// Return `None` when the file is missing or holds invalid JSON.
    #[must_use]
    pub fn load(&self) -> Option<CachedSession> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Write the session atomically with mode 0600.
    ///
    /// # Errors
    ///
    /// Return the I/O error when the directory, the temporary file, the write
    /// or the rename fails.
    pub fn save(&self, session: &CachedSession) -> io::Result<()> {
        let bytes = serde_json::to_vec(session).map_err(io::Error::other)?;
        write_atomic(&self.path, &bytes)
    }

    /// Remove the session file, ignoring a missing file.
    ///
    /// # Errors
    ///
    /// Return the I/O error when the file exists and cannot be removed.
    pub fn clear(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
}

/// Return the cache directory from an environment lookup.
///
/// Use `$XDG_CACHE_HOME/sagemcom` when `XDG_CACHE_HOME` is an absolute path,
/// else `$HOME/.cache/sagemcom`. Return `None` when neither variable yields a
/// directory.
#[must_use]
pub fn cache_dir(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(root) = env("XDG_CACHE_HOME").filter(|value| Path::new(value).is_absolute()) {
        return Some(PathBuf::from(root).join(CACHE_DIR_NAME));
    }
    let home = env("HOME").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(home).join(".cache").join(CACHE_DIR_NAME))
}

/// Return the cache directory from the process environment.
#[must_use]
pub fn default_cache_dir() -> Option<PathBuf> {
    cache_dir(&config::process_env)
}

/// Open the session cache for one identity, creating the key when needed.
///
/// # Errors
///
/// Return the warning text when the key cannot be created, read or decoded, or
/// when the key or the existing session file grants group or other access. The
/// caller disables the cache for the run; a failure never aborts the command.
pub fn open(dir: &Path, identity: &CacheIdentity) -> Result<SessionCache, String> {
    let key = load_or_create_key(dir).map_err(|reason| format!("{WARNING_PREFIX}: {reason}"))?;
    let name = session_file_name(&key, identity)
        .map_err(|reason| format!("{WARNING_PREFIX}: {reason}"))?;
    let path = dir.join(name);
    if std::fs::metadata(&path).is_ok_and(|metadata| !is_private(&metadata)) {
        return Err(format!(
            "{WARNING_PREFIX}: the session file grants group or other access"
        ));
    }
    Ok(SessionCache { path })
}

/// Return the HMAC-SHA512 cache file name for one identity.
///
/// # Errors
///
/// Return the key error that HMAC-SHA512 reports. The algorithm accepts a key
/// of any length, so the error never occurs; the caller disables the cache
/// with a warning instead of panicking if it does.
fn session_file_name(key: &[u8], identity: &CacheIdentity) -> Result<String, String> {
    let mut mac = <HmacSha512 as Mac>::new_from_slice(key)
        .map_err(|_| "the cache key is not a valid HMAC key".to_owned())?;
    mac.update(identity.cache_message().as_bytes());
    let digest = mac.finalize().into_bytes();
    let hex = hex_encode(digest.as_slice());
    let prefix: String = hex.chars().take(FILE_NAME_HEX_LEN).collect();
    Ok(format!("{prefix}{FILE_SUFFIX}"))
}

/// Return whether one file is readable only by its owner.
#[expect(
    clippy::verbose_bit_mask,
    reason = "the 0o077 mask names the group and other permission bits"
)]
fn is_private(metadata: &std::fs::Metadata) -> bool {
    metadata.permissions().mode() & 0o077 == 0
}

/// Reject a cache key that a group or other user can read.
fn ensure_private_key(path: &Path) -> Result<(), String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("cannot stat {}: {error}", path.display()))?;
    if is_private(&metadata) {
        Ok(())
    } else {
        Err("the cache key grants group or other access".to_owned())
    }
}

/// Read the cache key, or create it once.
///
/// A key that a group or other user can read is rejected rather than trusted.
fn load_or_create_key(dir: &Path) -> Result<[u8; KEY_LEN], String> {
    let path = dir.join(KEY_FILE_NAME);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            ensure_private_key(&path)?;
            decode_key(text.trim())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => create_key(dir),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// Decode the 64-character hex key.
fn decode_key(text: &str) -> Result<[u8; KEY_LEN], String> {
    let bytes = hex_decode(text).ok_or_else(|| "the cache key is not valid hex".to_owned())?;
    <[u8; KEY_LEN]>::try_from(bytes.as_slice())
        .map_err(|_| "the cache key is not 32 bytes".to_owned())
}

/// Create the cache key with mode 0600, or read one a concurrent run created.
fn create_key(dir: &Path) -> Result<[u8; KEY_LEN], String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let mut key = [0u8; KEY_LEN];
    rand::rng().fill_bytes(&mut key);
    let text = hex_encode(&key);
    let path = dir.join(KEY_FILE_NAME);
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(KEY_MODE)
        .open(&path)
    {
        Ok(mut file) => {
            file.write_all(text.as_bytes())
                .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
            Ok(key)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            ensure_private_key(&path)?;
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            decode_key(text.trim())
        }
        Err(error) => Err(format!("cannot create {}: {error}", path.display())),
    }
}

/// Write `bytes` to a temporary file, then rename it over `path`.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "the cache path has no parent")
    })?;
    std::fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(FALLBACK_FILE_NAME);
    let mut suffix = [0u8; TEMP_SUFFIX_LEN];
    rand::rng().fill_bytes(&mut suffix);
    let temp = parent.join(format!(".{file_name}.{}.tmp", hex_encode(&suffix)));
    let result = write_new_file(&temp, bytes).and_then(|()| std::fs::rename(&temp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// Create one file with mode 0600 and write `bytes` to it.
fn write_new_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .open(path)?;
    file.write_all(bytes)?;
    file.flush()
}

/// Return the lowercase hexadecimal encoding of `bytes`.
fn hex_encode(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(hex_digit(byte >> 4));
        hex.push(hex_digit(byte & 0x0f));
    }
    hex
}

/// Decode one hexadecimal string.
fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut decoded = Vec::with_capacity(bytes.len() / 2);
    for [high, low] in bytes.as_chunks::<2>().0 {
        decoded.push((hex_value(*high)? << 4) | hex_value(*low)?);
    }
    Some(decoded)
}

/// Return the value of one hexadecimal digit.
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

/// Return the lowercase hexadecimal digit for a nibble.
fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        _ => char::from(b'a' + (nibble - 10)),
    }
}

#[cfg(test)]
mod tests;
