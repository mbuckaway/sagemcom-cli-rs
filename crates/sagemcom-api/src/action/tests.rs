// SPDX-License-Identifier: MIT

use serde_json::json;

use super::check_reply;
use crate::errors::ApiError;
use crate::session::Session;

#[test]
fn invalid_session_reset() {
    // Arrange
    let mut session = Session {
        id: 12_345,
        nonce: "abcdef1234567890".to_owned(),
        request_id: 7,
    };
    let reply = json!({
        "reply": {
            "error": {"description": "XMO_INVALID_SESSION_ERR"},
            "actions": [],
        }
    });

    // Act
    let result = check_reply(&reply, &mut session);

    // Assert
    assert_eq!(
        result,
        Err(ApiError::InvalidSession(
            "XMO_INVALID_SESSION_ERR".to_owned()
        ))
    );
    assert_eq!(session.id, 0);
    assert_eq!(session.nonce, "");
    assert_eq!(session.request_id, -1);
}
