// SPDX-License-Identifier: MIT

//! Unit tests for the XDG session cache.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sagemcom_api::SessionState;
use serde_json::json;

use super::{CacheIdentity, CachedSession, cache_dir, create_key, open, session_file_name};

/// Keep each temporary directory name unique within the process.
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Hold one temporary directory that removes itself on drop.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Result<Self, std::io::Error> {
        let unique = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "sagemcom-cli-cache-{}-{label}-{unique}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Return the identity of the fixed key vector.
fn identity() -> CacheIdentity {
    CacheIdentity {
        base_url: "http://192.168.1.1".to_owned(),
        user: "admin".to_owned(),
        password: "hunter2".to_owned(),
    }
}

/// Write one cache key file with the owner-only mode.
fn write_key(dir: &Path, contents: &str) -> Result<(), std::io::Error> {
    let path = dir.join("cache.key");
    std::fs::write(&path, contents)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
}

/// Return one session with values that survive a JSON roundtrip.
fn cached() -> CachedSession {
    CachedSession {
        state: SessionState {
            session_id: 42,
            nonce: "server-nonce".to_owned(),
            request_id: 7,
        },
        created: 1_700_000_000.25,
    }
}

#[test]
fn cache_key_hmac() {
    // Arrange — key `00..1f` and the identity below. The expected prefix was
    // computed independently with:
    // `python3 -c 'import hmac,hashlib; k=bytes(range(32));
    // m=f"http://192.168.1.1|admin|{hashlib.sha512(b"hunter2").hexdigest()}";
    // print(hmac.new(k, m.encode(), hashlib.sha512).hexdigest()[:16])'`.
    let key: [u8; 32] = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
        0x1e, 0x1f,
    ];

    // Act
    let name = session_file_name(&key, &identity());

    // Assert — HMAC-SHA512 accepts the key and yields the pinned name.
    assert_eq!(name, Ok("ef7bbea39df53327.json".to_owned()));
}

#[test]
fn cache_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("roundtrip")?;
    let cache = open(dir.path(), &identity()).expect("the cache is enabled");
    let session = cached();

    // Act
    cache.save(&session)?;

    // Assert
    assert_eq!(cache.load(), Some(session));
    let text = std::fs::read_to_string(cache.path())?;
    let value: serde_json::Value = serde_json::from_str(&text)?;
    assert_eq!(value.get("session_id"), Some(&json!(42)));
    assert_eq!(value.get("nonce"), Some(&json!("server-nonce")));
    assert_eq!(value.get("request_id"), Some(&json!(7)));
    assert_eq!(value.get("created"), Some(&json!(1_700_000_000.25)));
    assert_eq!(value.get("state"), None);
    Ok(())
}

#[test]
fn cache_reloads_after_new_instance() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("reload")?;
    let first = open(dir.path(), &identity()).expect("the first cache is enabled");
    first.save(&cached())?;

    // Act
    let cache = open(dir.path(), &identity()).expect("the second cache is enabled");

    // Assert
    assert_eq!(cache.load(), Some(cached()));
    Ok(())
}

#[test]
fn cache_mode_0600() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("mode")?;
    let cache = open(dir.path(), &identity()).expect("the cache is enabled");
    cache.save(&cached())?;

    // Act
    let key_mode = std::fs::metadata(dir.path().join("cache.key"))?
        .permissions()
        .mode()
        & 0o777;
    let session_mode = std::fs::metadata(cache.path())?.permissions().mode() & 0o777;

    // Assert
    assert_eq!(key_mode, 0o600);
    assert_eq!(session_mode, 0o600);
    Ok(())
}

#[test]
fn cache_missing_key_disables_with_warning() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — 64 characters, but not hexadecimal.
    let dir = TempDir::new("bad-key")?;
    write_key(dir.path(), &"z".repeat(64))?;

    // Act
    let warning = open(dir.path(), &identity()).expect_err("the cache is disabled");

    // Assert
    assert_eq!(
        warning,
        "session cache disabled: the cache key is not valid hex"
    );
    Ok(())
}

#[test]
fn cache_key_odd_length_disables_with_warning() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — 63 hexadecimal characters.
    let dir = TempDir::new("odd-key")?;
    write_key(dir.path(), &"0".repeat(63))?;

    // Act
    let warning = open(dir.path(), &identity()).expect_err("the cache is disabled");

    // Assert
    assert_eq!(
        warning,
        "session cache disabled: the cache key is not valid hex"
    );
    Ok(())
}

#[test]
fn cache_key_wrong_length_disables_with_warning() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — 62 hexadecimal characters decode to 31 bytes.
    let dir = TempDir::new("short-key")?;
    write_key(dir.path(), &"0".repeat(62))?;

    // Act
    let warning = open(dir.path(), &identity()).expect_err("the cache is disabled");

    // Assert
    assert_eq!(
        warning,
        "session cache disabled: the cache key is not 32 bytes"
    );
    Ok(())
}

#[test]
fn cache_unsafe_key_mode_disables_with_warning() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a valid key that a group or other user can read.
    let dir = TempDir::new("loose-key")?;
    let key_path = dir.path().join("cache.key");
    std::fs::write(&key_path, "00".repeat(32))?;
    std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o644))?;

    // Act
    let warning = open(dir.path(), &identity()).expect_err("the cache is disabled");

    // Assert
    assert_eq!(
        warning,
        "session cache disabled: the cache key grants group or other access"
    );
    Ok(())
}

#[test]
fn cache_key_directory_disables_with_warning() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a directory where the key file belongs.
    let dir = TempDir::new("key-dir")?;
    std::fs::create_dir(dir.path().join("cache.key"))?;

    // Act
    let warning = open(dir.path(), &identity()).expect_err("the cache is disabled");

    // Assert
    assert!(
        warning.starts_with("session cache disabled: cannot read "),
        "unexpected warning: {warning}"
    );
    Ok(())
}

#[test]
fn cache_unsafe_session_mode_disables_with_warning() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a saved session that a group or other user can read.
    let dir = TempDir::new("loose-session")?;
    let cache = open(dir.path(), &identity()).expect("the cache is enabled");
    cache.save(&cached())?;
    std::fs::set_permissions(cache.path(), std::fs::Permissions::from_mode(0o644))?;

    // Act
    let warning = open(dir.path(), &identity()).expect_err("the cache is disabled");

    // Assert
    assert_eq!(
        warning,
        "session cache disabled: the session file grants group or other access"
    );
    Ok(())
}

#[test]
fn cache_identity_debug_redacts_password() {
    // Arrange
    let identity = identity();

    // Act
    let rendered = format!("{identity:?}");

    // Assert
    assert!(!rendered.contains("hunter2"));
    assert!(rendered.contains("<redacted>"));
    assert!(rendered.contains("admin"));
}

#[test]
fn cache_clear() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("clear")?;
    let cache = open(dir.path(), &identity()).expect("the cache is enabled");
    cache.save(&cached())?;
    assert_eq!(cache.load(), Some(cached()));

    // Act
    cache.clear()?;

    // Assert
    assert_eq!(cache.load(), None);
    Ok(())
}

#[test]
fn cache_clear_missing_file_is_ok() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("clear-missing")?;
    let cache = open(dir.path(), &identity()).expect("the cache is enabled");

    // Act
    let result = cache.clear().map_err(|error| error.kind());

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn cache_dir_uses_xdg() {
    // Arrange
    let env = |key: &str| (key == "XDG_CACHE_HOME").then(|| "/xdg".to_owned());

    // Act
    let dir = cache_dir(&env);

    // Assert
    assert_eq!(dir, Some(PathBuf::from("/xdg/sagemcom")));
}

#[test]
fn cache_dir_uses_home() {
    // Arrange
    let env = |key: &str| (key == "HOME").then(|| "/home/user".to_owned());

    // Act
    let dir = cache_dir(&env);

    // Assert
    assert_eq!(dir, Some(PathBuf::from("/home/user/.cache/sagemcom")));
}

#[test]
fn cache_dir_none_without_home() {
    // Arrange
    let env = |_key: &str| -> Option<String> { None };

    // Act
    let dir = cache_dir(&env);

    // Assert
    assert_eq!(dir, None);
}

#[test]
fn cache_dir_ignores_empty_xdg() {
    // Arrange — an empty XDG root is not a directory, so HOME wins.
    let env = |key: &str| match key {
        "XDG_CACHE_HOME" => Some(String::new()),
        "HOME" => Some("/home/user".to_owned()),
        _ => None,
    };

    // Act
    let dir = cache_dir(&env);

    // Assert
    assert_eq!(dir, Some(PathBuf::from("/home/user/.cache/sagemcom")));
}

#[test]
fn cache_dir_ignores_relative_xdg() {
    // Arrange — a relative XDG root would resolve against the working directory.
    let env = |key: &str| match key {
        "XDG_CACHE_HOME" => Some("relative/cache".to_owned()),
        "HOME" => Some("/home/user".to_owned()),
        _ => None,
    };

    // Act
    let dir = cache_dir(&env);

    // Assert
    assert_eq!(dir, Some(PathBuf::from("/home/user/.cache/sagemcom")));
}

#[test]
fn cache_dir_ignores_empty_home() {
    // Arrange — an empty HOME is not a directory.
    let env = |key: &str| (key == "HOME").then(String::new);

    // Act
    let dir = cache_dir(&env);

    // Assert
    assert_eq!(dir, None);
}

#[test]
fn cache_creates_key_once() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a valid key already exists when creation races.
    let dir = TempDir::new("create-once")?;
    let existing = "00".repeat(32);
    write_key(dir.path(), &existing)?;

    // Act
    let key = create_key(dir.path()).expect("the existing key is read");

    // Assert
    assert_eq!(key, [0u8; 32]);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("cache.key"))?,
        existing
    );
    Ok(())
}

#[test]
fn cache_ignores_invalid_json() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("invalid-json")?;
    let cache = open(dir.path(), &identity()).expect("the cache is enabled");
    std::fs::write(cache.path(), "not json")?;

    // Act
    let loaded = cache.load();

    // Assert
    assert_eq!(loaded, None);
    Ok(())
}
