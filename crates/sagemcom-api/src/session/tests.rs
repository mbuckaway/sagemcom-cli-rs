// SPDX-License-Identifier: MIT

use super::Session;

#[test]
fn session_default_is_pre_login() {
    // Act
    let session = Session::default();

    // Assert
    assert_eq!(
        session,
        Session {
            id: 0,
            nonce: String::new(),
            request_id: -1,
        }
    );
}

#[test]
fn session_next_request_id_starts_at_zero() {
    // Arrange
    let mut session = Session::default();

    // Act
    let request_id = session.next_request_id();

    // Assert
    assert_eq!(request_id, 0);
}

#[test]
fn session_next_request_id_increments() {
    // Arrange
    let mut session = Session::default();
    let _ = session.next_request_id();

    // Act
    let request_id = session.next_request_id();

    // Assert
    assert_eq!(request_id, 1);
}

#[test]
fn session_next_request_id_after_logout_is_zero() {
    // Arrange
    let mut session = Session::default();
    let _ = session.next_request_id();
    session.reset_after_logout();

    // Act
    let request_id = session.next_request_id();

    // Assert
    assert_eq!(request_id, 0);
}

#[test]
fn session_reset_after_logout_clears_state() {
    // Arrange
    let mut session = Session {
        id: 12_345,
        nonce: "abcdef1234567890".to_owned(),
        request_id: 3,
    };

    // Act
    session.reset_after_logout();

    // Assert
    assert_eq!(
        session,
        Session {
            id: -1,
            nonce: String::new(),
            request_id: -1,
        }
    );
}

#[test]
fn session_reset_after_invalid_session_clears_to_zero() {
    // Arrange
    let mut session = Session {
        id: 12_345,
        nonce: "abcdef1234567890".to_owned(),
        request_id: 3,
    };

    // Act
    session.reset_after_invalid_session();

    // Assert
    assert_eq!(
        session,
        Session {
            id: 0,
            nonce: String::new(),
            request_id: -1,
        }
    );
}
