// SPDX-License-Identifier: MIT

use super::{
    ApiError, XMO_ACCESS_RESTRICTION_ERR, XMO_AUTHENTICATION_ERR, XMO_INVALID_PATH_ERR,
    XMO_LOGIN_RETRY_ERR, XMO_MAX_SESSION_COUNT_ERR, XMO_NON_WRITABLE_PARAMETER_ERR,
    XMO_UNKNOWN_PATH_ERR, from_error_description, from_legacy_status, from_transport,
};
use crate::transport::TransportError;

#[test]
fn from_error_description_authentication() {
    // Act
    let error = from_error_description(XMO_AUTHENTICATION_ERR);

    // Assert
    assert_eq!(
        error,
        ApiError::Authentication(XMO_AUTHENTICATION_ERR.to_owned())
    );
}

#[test]
fn from_error_description_access_restriction() {
    // Act
    let error = from_error_description(XMO_ACCESS_RESTRICTION_ERR);

    // Assert
    assert_eq!(
        error,
        ApiError::AccessRestriction(XMO_ACCESS_RESTRICTION_ERR.to_owned())
    );
}

#[test]
fn from_error_description_non_writable_parameter() {
    // Act
    let error = from_error_description(XMO_NON_WRITABLE_PARAMETER_ERR);

    // Assert
    assert_eq!(
        error,
        ApiError::NonWritableParameter(XMO_NON_WRITABLE_PARAMETER_ERR.to_owned())
    );
}

#[test]
fn from_error_description_invalid_path() {
    // Act
    let error = from_error_description(XMO_INVALID_PATH_ERR);

    // Assert
    assert_eq!(
        error,
        ApiError::UnknownPath(XMO_INVALID_PATH_ERR.to_owned())
    );
}

#[test]
fn from_error_description_unknown_path() {
    // Act
    let error = from_error_description(XMO_UNKNOWN_PATH_ERR);

    // Assert
    assert_eq!(
        error,
        ApiError::UnknownPath(XMO_UNKNOWN_PATH_ERR.to_owned())
    );
}

#[test]
fn from_error_description_max_session_count() {
    // Act
    let error = from_error_description(XMO_MAX_SESSION_COUNT_ERR);

    // Assert
    assert_eq!(error, ApiError::MaximumSessionCount);
}

#[test]
fn from_error_description_login_retry() {
    // Act
    let error = from_error_description(XMO_LOGIN_RETRY_ERR);

    // Assert
    assert_eq!(error, ApiError::LoginRetry(XMO_LOGIN_RETRY_ERR.to_owned()));
}

#[test]
fn from_error_description_other_is_unknown() {
    // Act
    let error = from_error_description("SOMETHING_UNEXPECTED");

    // Assert
    assert_eq!(error, ApiError::Unknown("SOMETHING_UNEXPECTED".to_owned()));
}

#[test]
fn from_legacy_status_400_is_bad_request() {
    // Act
    let error = from_legacy_status(400);

    // Assert
    assert_eq!(error, ApiError::BadRequest("http status 400".to_owned()));
}

#[test]
fn from_legacy_status_404_is_unsupported_host() {
    // Act
    let error = from_legacy_status(404);

    // Assert
    assert_eq!(
        error,
        ApiError::UnsupportedHost("http status 404".to_owned())
    );
}

#[test]
fn from_legacy_status_401_is_unknown() {
    // Act
    let error = from_legacy_status(401);

    // Assert
    assert_eq!(error, ApiError::Unknown("http status 401".to_owned()));
}

#[test]
fn from_legacy_status_500_is_unknown() {
    // Act
    let error = from_legacy_status(500);

    // Assert
    assert_eq!(error, ApiError::Unknown("http status 500".to_owned()));
}

#[test]
fn from_transport_connection() {
    // Arrange
    let transport_error = TransportError::Connection("refused".to_owned());

    // Act
    let error = from_transport(&transport_error);

    // Assert
    assert_eq!(error, ApiError::Connection("refused".to_owned()));
}

#[test]
fn from_transport_timeout() {
    // Arrange
    let transport_error = TransportError::Timeout;

    // Act
    let error = from_transport(&transport_error);

    // Assert
    assert_eq!(error, ApiError::Timeout);
}

#[test]
fn from_transport_tls() {
    // Arrange
    let transport_error = TransportError::Tls("bad anchor".to_owned());

    // Act
    let error = from_transport(&transport_error);

    // Assert
    assert_eq!(error, ApiError::Tls("bad anchor".to_owned()));
}
