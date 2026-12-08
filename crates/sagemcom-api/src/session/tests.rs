// SPDX-License-Identifier: MIT

use super::{ApiMode, CookieMap, Session, SessionState};

const NONCE: &str = "abcdef1234567890";

#[test]
fn session_default_is_pre_login() {
    // Act
    let session = Session::default();

    // Assert
    assert_eq!(session.id(), 0);
    assert_eq!(session.nonce(), "");
    assert_eq!(session.request_id(), -1);
    assert_eq!(session.mode(), ApiMode::Legacy);
    assert_eq!(session.cookies().len(), 0);
}

#[test]
fn session_next_request_id_starts_at_zero() {
    // Arrange
    let mut session = Session::default();

    // Act
    let request_id = session.next_request_id(false);

    // Assert
    assert_eq!(request_id, 0);
}

#[test]
fn session_next_request_id_increments() {
    // Arrange
    let mut session = Session::default();
    let _ = session.next_request_id(false);

    // Act
    let request_id = session.next_request_id(false);

    // Assert
    assert_eq!(request_id, 1);
}

#[test]
fn session_next_request_id_after_logout_is_zero() {
    // Arrange
    let mut session = Session::default();
    let _ = session.next_request_id(false);
    session.reset_after_logout();

    // Act
    let request_id = session.next_request_id(false);

    // Assert
    assert_eq!(request_id, 0);
}

#[test]
fn session_store_login_sets_id_and_nonce() {
    // Arrange
    let mut session = Session::default();

    // Act
    session.store_login(12_345, NONCE);

    // Assert
    assert_eq!(session.id(), 12_345);
    assert_eq!(session.nonce(), NONCE);
}

#[test]
fn session_logout_state() {
    // Arrange
    let mut session = Session::default();
    session.store_login(12_345, NONCE);
    let _ = session.next_request_id(false);

    // Act
    session.reset_after_logout();

    // Assert
    assert_eq!(session.id(), -1);
    assert_eq!(session.nonce(), "");
    assert_eq!(session.request_id(), -1);
}

#[test]
fn session_invalid_reset() {
    // Arrange
    let mut session = Session::default();
    session.store_login(12_345, NONCE);
    let _ = session.next_request_id(false);

    // Act
    session.reset_after_invalid_session();

    // Assert
    assert_eq!(session.id(), 0);
    assert_eq!(session.nonce(), "");
    assert_eq!(session.request_id(), -1);
}

#[test]
fn session_mode_transition() {
    // Arrange
    let mut session = Session::default();
    assert_eq!(session.mode(), ApiMode::Legacy);

    // Act
    session.set_mode(ApiMode::Rest);

    // Assert
    assert_eq!(session.mode(), ApiMode::Rest);
}

#[test]
fn cookie_ip_literal_rest() {
    // Arrange
    let mut session = Session::default();
    session.set_mode(ApiMode::Rest);

    // Act
    session.accept_cookie("sess", "abc");
    session.accept_cookie("sess", "def");

    // Assert
    assert_eq!(session.cookies().len(), 1);
    assert_eq!(session.cookies().get("sess"), Some("def"));
    assert_eq!(
        session.cookies().iter().collect::<Vec<_>>(),
        vec![("sess", "def")]
    );
}

#[test]
fn cookie_legacy_rejects() {
    // Arrange
    let mut session = Session::default();

    // Act
    session.accept_cookie("sess", "abc");

    // Assert
    assert_eq!(session.cookies().len(), 0);
    assert_eq!(session.cookies().get("sess"), None);
}

#[test]
fn cookie_debug_redacts_value() {
    // Arrange
    let mut session = Session::default();
    session.set_mode(ApiMode::Rest);
    session.accept_cookie("sess", "secret-cookie-value");

    // Act
    let rendered = format!("{:?}", session.cookies());

    // Assert
    assert!(!rendered.contains("secret-cookie-value"));
    assert!(rendered.contains("sess"));
}

#[test]
fn request_id_first_zero() {
    // Arrange — both policies pre-increment from the default -1.
    let mut api = Session::default();
    let mut saltrouter = Session::default();

    // Act
    let api_first = api.next_request_id(false);
    let saltrouter_first = saltrouter.next_request_id(true);

    // Assert
    assert_eq!(api_first, 0);
    assert_eq!(saltrouter_first, 0);
}

#[test]
fn session_debug_redacts_credentials() {
    // Arrange
    let mut session = Session::default();
    session.store_login(12_345, NONCE);

    // Act
    let rendered = format!("{session:?}");

    // Assert
    assert!(!rendered.contains("12345"));
    assert!(!rendered.contains(NONCE));
    assert!(rendered.contains("<redacted>"));
    assert!(rendered.contains("request_id"));
    assert!(rendered.contains("cookies"));
}

#[test]
fn cookie_map_is_empty() {
    // Arrange — an empty map and one holding a single cookie.
    let empty = CookieMap::default();
    let mut one = CookieMap::default();
    one.insert("sess", "abc");

    // Act and Assert
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert!(!one.is_empty());
    assert_eq!(one.len(), 1);
    assert_eq!(one.get("sess"), Some("abc"));
}

#[test]
fn cookie_absorb_and_header() {
    // Arrange — one real header with attributes, one bare pair, and two
    // malformed entries that carry no name.
    let mut cookies = CookieMap::default();

    // Act
    cookies.absorb(&["a=1; Path=/; HttpOnly", "b=2", "malformed", "=3"]);

    // Assert
    assert_eq!(cookies.len(), 2);
    assert_eq!(cookies.get("a"), Some("1"));
    assert_eq!(cookies.get("b"), Some("2"));
    assert_eq!(cookies.header(), Some("a=1; b=2".to_owned()));
}

#[test]
fn cookie_absorb_rejects_oversized_and_caps_count() {
    // Arrange — one boundary-sized pair, one oversized name and one oversized
    // value.
    let mut cookies = CookieMap::default();
    let max_name = "n".repeat(256);
    let oversized_name = "n".repeat(257);
    let max_value = "v".repeat(4096);
    let oversized_value = "v".repeat(4097);
    let boundary = format!("{max_name}={max_value}");
    let long_name = format!("{oversized_name}=x");
    let long_value = format!("short={oversized_value}");

    // Act
    cookies.absorb(&[boundary.as_str(), long_name.as_str(), long_value.as_str()]);

    // Assert — the boundary pair is kept and both oversized entries are skipped.
    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies.get(&max_name), Some(max_value.as_str()));
    assert_eq!(cookies.get(&oversized_name), None);
    assert_eq!(cookies.get("short"), None);

    // Arrange — more entries than the cookie cap.
    let mut capped = CookieMap::default();
    let entries = (0..40)
        .map(|index| format!("cookie{index}=value"))
        .collect::<Vec<_>>();
    let headers = entries.iter().map(String::as_str).collect::<Vec<_>>();

    // Act
    capped.absorb(&headers);

    // Assert
    assert_eq!(capped.len(), 32);
}

#[test]
fn cookie_reset_clears() {
    // Arrange
    let mut session = Session::default();
    session.set_mode(ApiMode::Rest);
    session.absorb_cookies(&["a=1", "b=2"]);

    // Act
    session.reset_after_logout();

    // Assert
    assert!(session.cookies().is_empty());
    assert_eq!(session.cookies().header(), None);
}

#[test]
fn cookie_legacy_rejects_header() {
    // Arrange — the default mode is legacy.
    let mut session = Session::default();

    // Act
    session.absorb_cookies(&["a=1"]);

    // Assert
    assert!(session.cookies().is_empty());
    assert_eq!(session.cookies().header(), None);
}

#[test]
fn invalid_session_keeps_cookies() {
    // Arrange
    let mut session = Session::default();
    session.set_mode(ApiMode::Rest);
    session.absorb_cookies(&["a=1"]);

    // Act
    session.reset_after_invalid_session();

    // Assert
    assert_eq!(session.cookies().get("a"), Some("1"));
    assert_eq!(session.cookies().header(), Some("a=1".to_owned()));
}

#[test]
fn session_restore_sets_state_and_clears_cookies() {
    // Arrange
    let mut session = Session::default();
    session.set_mode(ApiMode::Rest);
    session.accept_cookie("sess", "abc");

    // Act
    session.restore(SessionState {
        session_id: 9,
        nonce: "server-nonce".to_owned(),
        request_id: 5,
    });

    // Assert
    assert_eq!(session.id(), 9);
    assert_eq!(session.nonce(), "server-nonce");
    assert_eq!(session.request_id(), 5);
    assert!(session.cookies().is_empty());
}

#[test]
fn session_state_debug_redacts_session_id_and_nonce() {
    // Arrange
    let state = SessionState {
        session_id: 12_345,
        nonce: "secret-server-nonce".to_owned(),
        request_id: 42,
    };

    // Act
    let rendered = format!("{state:?}");

    // Assert
    assert!(!rendered.contains("12345"));
    assert!(!rendered.contains("secret-server-nonce"));
    assert_eq!(rendered.matches("<redacted>").count(), 2);
    assert!(rendered.contains("request_id: 42"));
}
