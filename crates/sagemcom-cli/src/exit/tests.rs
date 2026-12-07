// SPDX-License-Identifier: MIT

use sagemcom_api::ApiError;

use super::{error_type, exit_code};
use crate::cli::CliError;

#[test]
fn test_exit_codes_authentication_reply_is_three() {
    // Arrange
    let error = CliError::Api(ApiError::Authentication(
        "XMO_AUTHENTICATION_ERR".to_owned(),
    ));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 3);
}

#[test]
fn test_exit_codes_unauthorized_is_three() {
    // Arrange
    let error = CliError::Api(ApiError::Unauthorized("no session".to_owned()));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 3);
}

#[test]
fn test_exit_codes_login_retry_is_three() {
    // Arrange
    let error = CliError::Api(ApiError::LoginRetry("XMO_LOGIN_RETRY_ERR".to_owned()));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 3);
}

#[test]
fn test_exit_codes_maximum_session_count_is_three() {
    // Arrange
    let error = CliError::Api(ApiError::MaximumSessionCount);

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 3);
}

#[test]
fn test_exit_codes_unsupported_host_is_four() {
    // Arrange
    let error = CliError::Api(ApiError::UnsupportedHost("http status 404".to_owned()));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 4);
}

#[test]
fn test_exit_codes_bad_request_is_four() {
    // Arrange
    let error = CliError::Api(ApiError::BadRequest("http status 400".to_owned()));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 4);
}

#[test]
fn test_exit_codes_unknown_legacy_401_is_four() {
    // Arrange
    let error = CliError::Api(ApiError::Unknown("http status 401".to_owned()));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 4);
}

#[test]
fn test_exit_codes_unknown_path_is_four() {
    // Arrange
    let error = CliError::Api(ApiError::UnknownPath("XMO_UNKNOWN_PATH_ERR".to_owned()));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 4);
}

#[test]
fn test_exit_codes_non_writable_parameter_is_four() {
    // Arrange
    let error = CliError::Api(ApiError::NonWritableParameter(
        "XMO_NON_WRITABLE_PARAMETER_ERR".to_owned(),
    ));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 4);
}

#[test]
fn test_exit_codes_access_restriction_is_four() {
    // Arrange
    let error = CliError::Api(ApiError::AccessRestriction(
        "XMO_ACCESS_RESTRICTION_ERR".to_owned(),
    ));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 4);
}

#[test]
fn test_exit_codes_invalid_session_is_four() {
    // Arrange
    let error = CliError::Api(ApiError::InvalidSession(
        "XMO_INVALID_SESSION_ERR".to_owned(),
    ));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 4);
}

#[test]
fn test_exit_codes_protocol_is_four() {
    // Arrange
    let error = CliError::Api(ApiError::Protocol(
        "reply has no parameters.value".to_owned(),
    ));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 4);
}

#[test]
fn test_exit_codes_connection_is_five() {
    // Arrange
    let error = CliError::Api(ApiError::Connection("connection refused".to_owned()));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 5);
}

#[test]
fn test_exit_codes_timeout_is_five() {
    // Arrange
    let error = CliError::Api(ApiError::Timeout);

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 5);
}

#[test]
fn test_exit_codes_login_timeout_is_five() {
    // Arrange
    let error = CliError::Api(ApiError::LoginTimeout);

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 5);
}

#[test]
fn test_exit_codes_tls_is_five() {
    // Arrange
    let error = CliError::Api(ApiError::Tls("invalid pem".to_owned()));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 5);
}

#[test]
fn test_exit_codes_usage_is_two() {
    // Arrange
    let error = CliError::Usage("bad flag".to_owned());

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 2);
}

#[test]
fn test_error_type_authentication_is_authentication() {
    // Arrange
    let error = CliError::Api(ApiError::Authentication(
        "XMO_AUTHENTICATION_ERR".to_owned(),
    ));

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "authentication");
}

#[test]
fn test_error_type_unauthorized_is_authentication() {
    // Arrange
    let error = CliError::Api(ApiError::Unauthorized("no session".to_owned()));

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "authentication");
}

#[test]
fn test_error_type_unknown_is_unknown() {
    // Arrange
    let error = CliError::Api(ApiError::Unknown("http status 401".to_owned()));

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "unknown");
}

#[test]
fn test_error_type_unknown_path_is_router() {
    // Arrange
    let error = CliError::Api(ApiError::UnknownPath("XMO_UNKNOWN_PATH_ERR".to_owned()));

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "router");
}

#[test]
fn test_error_type_connection_is_network() {
    // Arrange
    let error = CliError::Api(ApiError::Connection("connection refused".to_owned()));

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "network");
}

#[test]
fn test_error_type_timeout_is_network() {
    // Arrange
    let error = CliError::Api(ApiError::Timeout);

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "network");
}

#[test]
fn test_error_type_login_timeout_is_network() {
    // Arrange
    let error = CliError::Api(ApiError::LoginTimeout);

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "network");
}

#[test]
fn test_error_type_tls_is_network() {
    // Arrange
    let error = CliError::Api(ApiError::Tls("invalid pem".to_owned()));

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "network");
}

#[test]
fn test_error_type_usage_is_usage() {
    // Arrange
    let error = CliError::Usage("bad flag".to_owned());

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "usage");
}

#[test]
fn test_exit_codes_not_supported_in_rest_is_two() {
    // Arrange
    let error = CliError::Api(ApiError::NotSupportedInRest(
        "get_value_by_xpath is legacy-only".to_owned(),
    ));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 2);
}

#[test]
fn test_error_type_not_supported_in_rest_is_usage() {
    // Arrange
    let error = CliError::Api(ApiError::NotSupportedInRest(
        "get_value_by_xpath is legacy-only".to_owned(),
    ));

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "usage");
}
