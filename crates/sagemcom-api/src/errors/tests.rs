// SPDX-License-Identifier: MIT

use super::{
    ApiError, RouterError, XMO_ACCESS_RESTRICTION_ERR, XMO_AUTHENTICATION_ERR,
    XMO_INVALID_PATH_ERR, XMO_INVALID_SESSION_ERR, XMO_LOGIN_RETRY_ERR, XMO_MAX_SESSION_COUNT_ERR,
    XMO_NON_WRITABLE_PARAMETER_ERR, XMO_REQUEST_ID_ERR, XMO_SESSION_LOGOUT_ERR,
    XMO_SESSION_TIMEOUT_ERR, XMO_UNKNOWN_PATH_ERR, from_error_description, from_legacy_status,
    from_rest_status, from_transport, is_session_error,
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
fn from_error_description_invalid_session() {
    // Act
    let error = from_error_description(XMO_INVALID_SESSION_ERR);

    // Assert
    assert_eq!(
        error,
        ApiError::InvalidSession(XMO_INVALID_SESSION_ERR.to_owned())
    );
}

#[test]
fn from_error_description_session_variants() {
    // Arrange — the three other session descriptions share one typed variant.
    let descriptions = [
        XMO_SESSION_TIMEOUT_ERR,
        XMO_SESSION_LOGOUT_ERR,
        XMO_REQUEST_ID_ERR,
    ];

    // Act
    let mapped: Vec<ApiError> = descriptions
        .iter()
        .map(|description| from_error_description(description))
        .collect();

    // Assert — a terminal session error stays a re-login-triggering variant.
    assert_eq!(
        mapped,
        vec![
            ApiError::InvalidSession(XMO_SESSION_TIMEOUT_ERR.to_owned()),
            ApiError::InvalidSession(XMO_SESSION_LOGOUT_ERR.to_owned()),
            ApiError::InvalidSession(XMO_REQUEST_ID_ERR.to_owned()),
        ]
    );
}

#[test]
fn from_legacy_status_400_is_bad_request() {
    // Act
    let error = from_legacy_status(400, "bad request body");

    // Assert
    assert_eq!(error, ApiError::BadRequest("bad request body".to_owned()));
}

#[test]
fn from_legacy_status_404_is_unsupported_host() {
    // Act
    let error = from_legacy_status(404, "missing endpoint");

    // Assert
    assert_eq!(
        error,
        ApiError::UnsupportedHost("missing endpoint".to_owned())
    );
}

#[test]
fn from_legacy_status_401_is_unknown() {
    // Act
    let error = from_legacy_status(401, "unauthorized body");

    // Assert
    assert_eq!(error, ApiError::Unknown("unauthorized body".to_owned()));
}

#[test]
fn from_legacy_status_500_is_unknown() {
    // Act
    let error = from_legacy_status(500, "server error body");

    // Assert
    assert_eq!(error, ApiError::Unknown("server error body".to_owned()));
}

#[test]
fn transport_status_map() {
    // Arrange — 400, 404 and two other non-200 statuses, each with its body.
    let statuses = [
        (400_u16, "400 body"),
        (404, "404 body"),
        (401, "401 body"),
        (500, "500 body"),
    ];

    // Act
    let mapped: Vec<ApiError> = statuses
        .iter()
        .map(|(status, body)| from_legacy_status(*status, body))
        .collect();

    // Assert
    assert_eq!(
        mapped,
        vec![
            ApiError::BadRequest("400 body".to_owned()),
            ApiError::UnsupportedHost("404 body".to_owned()),
            ApiError::Unknown("401 body".to_owned()),
            ApiError::Unknown("500 body".to_owned()),
        ]
    );
}

#[test]
fn rest_status_map() {
    // Arrange — 401, 403, 404, 400 and another non-200 status, each with its body.
    let statuses = [
        (401_u16, "401 body"),
        (403, "403 body"),
        (404, "404 body"),
        (400, "400 body"),
        (500, "500 body"),
    ];

    // Act
    let mapped: Vec<ApiError> = statuses
        .iter()
        .map(|(status, body)| from_rest_status(*status, body))
        .collect();

    // Assert
    assert_eq!(
        mapped,
        vec![
            ApiError::Unauthorized("401 body".to_owned()),
            ApiError::Unauthorized("403 body".to_owned()),
            ApiError::UnsupportedHost("404 body".to_owned()),
            ApiError::BadRequest("400 body".to_owned()),
            ApiError::Unknown("500 body".to_owned()),
        ]
    );
}

#[test]
fn from_transport_connection() {
    // Arrange
    let transport_error = TransportError::Connect("refused".to_owned());

    // Act
    let error = from_transport(&transport_error);

    // Assert
    assert_eq!(error, ApiError::Connection("refused".to_owned()));
}

#[test]
fn from_transport_io_also_maps_to_connection() {
    // Arrange
    let transport_error = TransportError::Io("connection reset by peer".to_owned());

    // Act
    let error = from_transport(&transport_error);

    // Assert
    assert_eq!(
        error,
        ApiError::Connection("connection reset by peer".to_owned())
    );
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

#[test]
fn error_map_golden() {
    // Arrange — one row per request-level description, then the fallback
    let descriptions = [
        XMO_AUTHENTICATION_ERR,
        XMO_ACCESS_RESTRICTION_ERR,
        XMO_MAX_SESSION_COUNT_ERR,
        XMO_LOGIN_RETRY_ERR,
        "XMO_SOMETHING_ELSE",
    ];

    // Act
    let mapped: Vec<ApiError> = descriptions
        .iter()
        .map(|description| from_error_description(description))
        .collect();

    // Assert
    assert_eq!(
        mapped,
        vec![
            ApiError::Authentication(XMO_AUTHENTICATION_ERR.to_owned()),
            ApiError::AccessRestriction(XMO_ACCESS_RESTRICTION_ERR.to_owned()),
            ApiError::MaximumSessionCount,
            ApiError::LoginRetry(XMO_LOGIN_RETRY_ERR.to_owned()),
            ApiError::Unknown("XMO_SOMETHING_ELSE".to_owned()),
        ]
    );
}

#[test]
fn auth_is_unauthorized() {
    // Arrange
    let errors = [
        ApiError::Authentication(XMO_AUTHENTICATION_ERR.to_owned()),
        ApiError::Unauthorized("no session".to_owned()),
        ApiError::BadRequest("http status 400".to_owned()),
        ApiError::UnknownPath(XMO_UNKNOWN_PATH_ERR.to_owned()),
    ];

    // Act
    let unauthorized = errors.map(|error| error.is_unauthorized());

    // Assert
    assert_eq!(unauthorized, [true, true, false, false]);
}

#[test]
fn is_session_error_code_outside_set() {
    // Arrange — a present numeric code outside `SESSION_ERRORS` and a session
    // description that must not be used as a fallback.
    let code = Some(16_777_240);

    // Act
    let is_session = is_session_error(code, XMO_INVALID_SESSION_ERR);

    // Assert — the numeric code suppresses the description fallback, matching
    // the oracle's `code in SESSION_ERRORS` check (`sr_client.py:43-48`).
    assert!(!is_session);
}

#[test]
fn poisoned_lock_maps_to_protocol() {
    // Arrange
    let mutex = std::sync::Mutex::new(0_u8);
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = mutex.lock().expect("the first lock succeeds");
        panic!("poison the lock");
    }));
    assert!(poisoned.is_err());

    // Act
    let error = mutex
        .lock()
        .err()
        .map(ApiError::from)
        .expect("the lock stays poisoned");

    // Assert
    assert_eq!(error, ApiError::Protocol("lock poisoned".to_owned()));
}

#[test]
fn authentication_display_is_raw_description() {
    // Arrange
    let error = ApiError::Authentication(XMO_AUTHENTICATION_ERR.to_owned());

    // Act
    let text = error.to_string();

    // Assert — the oracle emits the raw description (`cli.py:215-217`).
    assert_eq!(text, XMO_AUTHENTICATION_ERR);
}

#[test]
fn unauthorized_display_is_raw_description() {
    // Arrange
    let error = ApiError::Unauthorized("no session".to_owned());

    // Act
    let text = error.to_string();

    // Assert
    assert_eq!(text, "no session");
}

#[test]
fn unknown_path_display_is_raw_description() {
    // Arrange
    let error = ApiError::UnknownPath(XMO_UNKNOWN_PATH_ERR.to_owned());

    // Act
    let text = error.to_string();

    // Assert
    assert_eq!(text, XMO_UNKNOWN_PATH_ERR);
}

#[test]
fn unknown_display_is_raw_description() {
    // Arrange
    let error = ApiError::Unknown("http status 500".to_owned());

    // Act
    let text = error.to_string();

    // Assert
    assert_eq!(text, "http status 500");
}

#[test]
fn router_display_is_raw_description() {
    // Arrange
    let error = ApiError::Router(RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: Some(16_777_248),
        xpath: Some("Device/Nope".to_owned()),
    });

    // Act
    let text = error.to_string();

    // Assert — no `thiserror` prefix (`cli.py:218-220`).
    assert_eq!(text, "XMO_UNKNOWN_PATH_ERR");
}

#[test]
fn router_error_carries_code_and_xpath() {
    // Arrange
    let error = RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: Some(16_777_248),
        xpath: Some("Device/Nope".to_owned()),
    };

    // Act
    let cloned = error.clone();

    // Assert
    assert_eq!(cloned, error);
    assert_eq!(cloned.code, Some(16_777_248));
    assert_eq!(cloned.xpath.as_deref(), Some("Device/Nope"));
}

#[test]
fn auth_and_router_variants_display_raw_descriptions() {
    // Arrange — every auth- and router-class variant renders its raw payload
    // (`cli.py:215-220`).
    let cases = [
        (ApiError::Authentication("a".to_owned()), "a"),
        (ApiError::AccessRestriction("b".to_owned()), "b"),
        (ApiError::NonWritableParameter("c".to_owned()), "c"),
        (ApiError::UnknownPath("d".to_owned()), "d"),
        (ApiError::LoginRetry("e".to_owned()), "e"),
        (ApiError::InvalidSession("f".to_owned()), "f"),
        (ApiError::Unauthorized("g".to_owned()), "g"),
        (ApiError::UnsupportedHost("h".to_owned()), "h"),
        (ApiError::BadRequest("i".to_owned()), "i"),
        (ApiError::Unknown("j".to_owned()), "j"),
        (ApiError::Protocol("k".to_owned()), "k"),
    ];

    // Act
    let rendered: Vec<String> = cases.iter().map(|(error, _)| error.to_string()).collect();

    // Assert
    let expected: Vec<&str> = cases.iter().map(|(_, expected)| *expected).collect();
    assert_eq!(rendered, expected);
}
