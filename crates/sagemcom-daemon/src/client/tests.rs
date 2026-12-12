// SPDX-License-Identifier: MIT

use sagemcom_api::ApiError;

use super::{LoginFailure, classify_login_error};

#[test]
fn test_client_classify_login_authentication_is_auth() {
    // Arrange
    let error = ApiError::Authentication("rejected".to_owned());

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Auth);
}

#[test]
fn test_client_classify_login_login_retry_is_unreachable() {
    // Arrange — a lockout is answered by the modem, so it is not a transport
    // class and must not feed the stuck counter.
    let error = ApiError::LoginRetry("locked".to_owned());

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Unreachable);
}

#[test]
fn test_client_classify_login_invalid_session_is_auth() {
    // Arrange
    let error = ApiError::InvalidSession("expired".to_owned());

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Auth);
}

#[test]
fn test_client_classify_login_login_timeout_is_network() {
    // Arrange — a timeout is transient, not a rejected credential.
    let error = ApiError::LoginTimeout;

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Network);
}

#[test]
fn test_client_classify_login_connection_is_network() {
    // Arrange
    let error = ApiError::Connection("refused".to_owned());

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Network);
}

#[test]
fn test_client_classify_login_timeout_is_network() {
    // Arrange
    let error = ApiError::Timeout;

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Network);
}

#[test]
fn test_client_classify_login_tls_is_network() {
    // Arrange
    let error = ApiError::Tls("bad certificate".to_owned());

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Network);
}

#[test]
fn test_client_classify_login_protocol_is_unreachable() {
    // Arrange
    let error = ApiError::Protocol("undecodable reply".to_owned());

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Unreachable);
}

#[test]
fn test_client_classify_login_unauthenticated_session_is_unreachable() {
    // Arrange
    let error = ApiError::Unauthorized("no session".to_owned());

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Unreachable);
}

#[test]
fn test_client_classify_login_unsupported_host_is_unreachable() {
    // Arrange
    let error = ApiError::UnsupportedHost("no legacy API".to_owned());

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Unreachable);
}

#[test]
fn test_client_classify_login_not_supported_in_rest_is_unreachable() {
    // Arrange
    let error = ApiError::NotSupportedInRest("get_wan_status".to_owned());

    // Act
    let failure = classify_login_error(&error);

    // Assert
    assert_eq!(failure, LoginFailure::Unreachable);
}
