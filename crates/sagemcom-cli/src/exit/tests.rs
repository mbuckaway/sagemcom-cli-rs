// SPDX-License-Identifier: MIT

use std::path::PathBuf;

use sagemcom_api::{ApiError, RouterError};
use serde_json::json;

use super::{EXIT_UNEXPECTED, error_type, exit_code};
use crate::cli::CliError;
use crate::daemon_client::{DaemonError, DaemonKind};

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
fn test_error_type_authentication_is_auth() {
    // Arrange
    let error = CliError::Api(ApiError::Authentication(
        "XMO_AUTHENTICATION_ERR".to_owned(),
    ));

    // Act
    let kind = error_type(&error);

    // Assert — the oracle names this class `auth` (`cli.py:215-217`).
    assert_eq!(kind, "auth");
}

#[test]
fn test_error_type_unauthorized_is_auth() {
    // Arrange
    let error = CliError::Api(ApiError::Unauthorized("no session".to_owned()));

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "auth");
}

#[test]
fn test_error_type_unknown_is_router() {
    // Arrange
    let error = CliError::Api(ApiError::Unknown("http status 401".to_owned()));

    // Act
    let kind = error_type(&error);

    // Assert — every non-auth API failure is an XmoError (`cli.py:218-220`).
    assert_eq!(kind, "router");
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

/// Wrap one API error as a CLI error.
fn api(error: ApiError) -> CliError {
    CliError::Api(error)
}

/// Build one daemon response error for the exit table.
fn daemon_response(status: u16, kind: DaemonKind, field: Option<&str>) -> CliError {
    CliError::Daemon(DaemonError::Response {
        status,
        kind,
        message: "daemon message".to_owned(),
        field: field.map(str::to_owned),
    })
}

/// Build one row for every CLI-level error, with its expected code and type.
fn cli_error_cases() -> Vec<(CliError, u8, &'static str)> {
    vec![
        (CliError::Usage("bad flag".to_owned()), 2, "usage"),
        (
            CliError::Confirmation {
                message: "m".to_owned(),
                actions: Some(json!([])),
            },
            6,
            "confirmation_required",
        ),
        (
            CliError::NotFound {
                what: "host".to_owned(),
                ident: "x".to_owned(),
            },
            7,
            "not_found",
        ),
        (
            CliError::Daemon(DaemonError::Transport("socket".to_owned())),
            5,
            "network",
        ),
        (
            daemon_response(400, DaemonKind::Validation, Some("daemon.interval_secs")),
            2,
            "validation",
        ),
        (daemon_response(409, DaemonKind::Busy, None), 4, "busy"),
        (daemon_response(409, DaemonKind::Stuck, None), 4, "stuck"),
        (daemon_response(502, DaemonKind::Modem, None), 4, "modem"),
        (CliError::Daemon(DaemonError::Malformed), 4, "internal"),
        (
            CliError::Daemon(DaemonError::Discovery {
                path: PathBuf::from("/tmp/daemon.toml"),
                message: "bad toml".to_owned(),
            }),
            2,
            "usage",
        ),
    ]
}

/// Build one row for every API error, with its expected code and type.
fn api_error_cases() -> Vec<(CliError, u8, &'static str)> {
    vec![
        (api(ApiError::Authentication("a".to_owned())), 3, "auth"),
        (api(ApiError::Unauthorized("a".to_owned())), 3, "auth"),
        (api(ApiError::LoginRetry("a".to_owned())), 3, "auth"),
        (api(ApiError::MaximumSessionCount), 3, "auth"),
        (
            api(ApiError::AccessRestriction("a".to_owned())),
            4,
            "router",
        ),
        (
            api(ApiError::NonWritableParameter("a".to_owned())),
            4,
            "router",
        ),
        (api(ApiError::UnknownPath("a".to_owned())), 4, "router"),
        (api(ApiError::UnsupportedHost("a".to_owned())), 4, "router"),
        (api(ApiError::BadRequest("a".to_owned())), 4, "router"),
        (api(ApiError::InvalidSession("a".to_owned())), 4, "router"),
        (api(ApiError::Protocol("a".to_owned())), 4, "router"),
        (
            api(ApiError::Router(RouterError {
                description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
                code: Some(16_777_248),
                xpath: Some("Device/Nope".to_owned()),
            })),
            4,
            "router",
        ),
        (api(ApiError::Unknown("a".to_owned())), 4, "router"),
        (api(ApiError::Connection("a".to_owned())), 5, "network"),
        (api(ApiError::Timeout), 5, "network"),
        (api(ApiError::LoginTimeout), 5, "network"),
        (api(ApiError::Tls("a".to_owned())), 5, "network"),
        (
            api(ApiError::NotSupportedInRest("a".to_owned())),
            2,
            "usage",
        ),
    ]
}

/// Build one row for every CLI and API error, with its expected code and type.
fn error_cases() -> Vec<(CliError, u8, &'static str)> {
    cli_error_cases()
        .into_iter()
        .chain(api_error_cases())
        .collect()
}

#[test]
fn test_exit_map() {
    // Arrange
    let cases = error_cases();

    // Act
    let mapped: Vec<(u8, &'static str)> = cases
        .iter()
        .map(|(error, _code, _kind)| (exit_code(error), error_type(error)))
        .collect();

    // Assert
    let expected: Vec<(u8, &'static str)> = cases
        .iter()
        .map(|(_error, code, kind)| (*code, *kind))
        .collect();
    assert_eq!(mapped, expected);
}

#[test]
fn test_exit_unexpected_one_is_unwired() {
    // Arrange
    let cases = error_cases();

    // Act
    let codes: Vec<u8> = cases
        .iter()
        .map(|(error, _code, _kind)| exit_code(error))
        .collect();

    // Assert
    assert_eq!(EXIT_UNEXPECTED, 1);
    assert!(!codes.contains(&EXIT_UNEXPECTED));
}

#[test]
fn test_exit_codes_router_is_four() {
    // Arrange
    let error = CliError::Api(ApiError::Router(RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: Some(16_777_248),
        xpath: Some("Device/Nope".to_owned()),
    }));

    // Act
    let code = exit_code(&error);

    // Assert
    assert_eq!(code, 4);
}

#[test]
fn test_error_type_router_is_router() {
    // Arrange
    let error = CliError::Api(ApiError::Router(RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: None,
        xpath: None,
    }));

    // Act
    let kind = error_type(&error);

    // Assert
    assert_eq!(kind, "router");
}
