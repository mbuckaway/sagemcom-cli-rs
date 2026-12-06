// SPDX-License-Identifier: MIT

//! Walk one legacy reply and map its request- and action-level errors.

use serde_json::Value;

use crate::errors::{
    ApiError, XMO_ACCESS_RESTRICTION_ERR, XMO_AUTHENTICATION_ERR, XMO_INVALID_SESSION_ERR,
    XMO_LOGIN_RETRY_ERR, XMO_MAX_SESSION_COUNT_ERR, XMO_NO_ERR, XMO_OK_DESCRIPTION,
    XMO_REQUEST_ACTION_ERR, XMO_REQUEST_NO_ERR, from_error_description,
};
use crate::session::Session;

/// Apply the `__send` and `throw_if_error` stages in oracle order.
///
/// An invalid session resets the session before the error is returned
/// (`client.py:279-283`).
pub(crate) fn check_reply(reply: &Value, session: &mut Session) -> Result<(), ApiError> {
    let description = error_description(reply)?;
    if description == XMO_REQUEST_NO_ERR || description == XMO_OK_DESCRIPTION {
        return Ok(());
    }
    if description == XMO_INVALID_SESSION_ERR {
        session.reset_after_invalid_session();
        return Err(ApiError::InvalidSession(description.to_owned()));
    }
    throw_if_error(reply, description)
}

/// Return the request-level error description.
fn error_description(reply: &Value) -> Result<&str, ApiError> {
    reply
        .pointer("/reply/error/description")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::Protocol("reply.error.description is missing".to_owned()))
}

/// Raise for a request-level error, otherwise for the first failed action.
fn throw_if_error(reply: &Value, request_description: &str) -> Result<(), ApiError> {
    if is_request_error(request_description) {
        return Err(from_error_description(request_description));
    }
    if request_description != XMO_REQUEST_ACTION_ERR {
        return Ok(());
    }
    let actions = reply
        .pointer("/reply/actions")
        .and_then(Value::as_array)
        .ok_or_else(|| ApiError::Protocol("reply.actions is missing".to_owned()))?;
    for action in actions {
        let description = action
            .pointer("/error/description")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::Protocol("action.error.description is missing".to_owned()))?;
        if description == XMO_NO_ERR {
            continue;
        }
        return Err(from_error_description(description));
    }
    Ok(())
}

/// Return whether a request-level description fails the whole request.
fn is_request_error(description: &str) -> bool {
    matches!(
        description,
        XMO_AUTHENTICATION_ERR
            | XMO_ACCESS_RESTRICTION_ERR
            | XMO_MAX_SESSION_COUNT_ERR
            | XMO_LOGIN_RETRY_ERR
    )
}

#[cfg(test)]
mod tests;
