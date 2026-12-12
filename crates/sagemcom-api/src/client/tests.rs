// SPDX-License-Identifier: MIT

//! Unit tests for the `client` module.
//!
//! The REST/AUTO request-pipeline contract suite lives in this module:
//!
//! - `rest_contract_endpoint_shapes` pins the six `/api/v1` shapes through the
//!   `Transport` seam: `POST /login`, `POST /logout`, `GET /device`,
//!   `GET /home`, `GET /hosts`, `POST /device/reboot`.
//! - The cookie tests pin accept-on-login, replay on the next request, clear
//!   on logout and rejection in legacy mode.
//! - The `auto_*` tests pin the `ApiMode::AUTO` branches: legacy first; REST
//!   fallback on `UnsupportedHost` or on `Unknown`/`BadRequest` text carrying
//!   "service unavailable" or "<html"; no fallback on authentication; legacy
//!   state restored when the REST login also fails.
//!
//! The value-method contract suite covers the four §3.1 rows:
//! `get_value_by_xpath`, `get_values_by_xpaths`, `set_value_by_xpath` and
//! `set_values_by_xpaths`. Its assertions pin the oracle percent-encoding of
//! an xpath, the `ignore_unknown_paths` suppression per action, the Python
//! `str()` coercion table for a write value, and the input-order action
//! numbering. `value_suite_decoded_req` decodes the recorded `req` form field
//! for one plural read and one plural write, so the wire actions are asserted
//! after JSON decoding rather than as raw form text.
//!
//! The REST hosts suite covers the `/api/v1/home` then `/api/v1/hosts` parsers:
//! the explicit field map, the interface detection, the mixed-boolean
//! coercion, and every fallback rule (`client.py:429-542,805-825`).

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::{
    Client, ClientConfig, NonceSource, RandNonceSource, RestBody, decode_reply, endpoint,
    is_unsupported_rest_endpoint, python_str, should_fallback_to_rest,
};
use crate::auth::{
    EncryptionMethod, auth_key, auth_key_sha512, credential_sha512, nonce_upper, sha512_hex,
};
use crate::errors::{ApiError, RouterError};
use crate::retry::{self, Clock, RetryPolicy};
use crate::session::{ApiMode, SessionState};
use crate::transport::{BoxFuture, HttpRequest, HttpResponse, Transport, TransportError};
use crate::{Action, DeviceInfo, SpeedTestResult};

const USER: &str = "admin";
const CREDENTIAL: &str = "fixture-input"; // ggignore — non-secret test fixture
const NONCE: u64 = 123_456;
/// Set the server nonce in the `login_success.json` fixture.
const SERVER_NONCE: &str = "abcdef1234567890";

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/python-sagemcom-api")
        .join(name);
    std::fs::read(&path).expect("fixture is readable")
}

fn config() -> ClientConfig {
    ClientConfig {
        host: "192.168.1.1".to_owned(),
        user: USER.to_owned(),
        password: CREDENTIAL.to_owned(),
        saltrouter_compat: false,
        authentication_method: EncryptionMethod::Sha512,
        api_mode: ApiMode::Legacy,
        min_request_interval: Duration::ZERO,
    }
}

fn rest_config() -> ClientConfig {
    ClientConfig {
        api_mode: ApiMode::Rest,
        ..config()
    }
}

fn auto_config() -> ClientConfig {
    ClientConfig {
        api_mode: ApiMode::Auto,
        ..config()
    }
}

fn saltrouter_config() -> ClientConfig {
    ClientConfig {
        saltrouter_compat: true,
        ..config()
    }
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the recorder queue holds a Result so a test can seed a transport failure"
)]
fn ok_response(body: Vec<u8>) -> Result<HttpResponse, TransportError> {
    Ok(HttpResponse {
        status: 200,
        headers: Vec::new(),
        body,
    })
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the recorder queue holds a Result so a test can seed a transport failure"
)]
fn status_response(status: u16, body: &str) -> Result<HttpResponse, TransportError> {
    Ok(HttpResponse {
        status,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    })
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the recorder queue holds a Result so a test can seed a transport failure"
)]
fn response(
    status: u16,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<HttpResponse, TransportError> {
    Ok(HttpResponse {
        status,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        body: body.to_vec(),
    })
}

fn json_response(body: &str) -> Result<HttpResponse, TransportError> {
    response(
        200,
        &[("content-type", "application/json")],
        body.as_bytes(),
    )
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the call site builds a literal action list that the JSON macro consumes"
)]
fn reply(request_description: &str, actions: Vec<Value>) -> Vec<u8> {
    json!({
        "reply": {
            "error": {"description": request_description},
            "actions": actions,
        }
    })
    .to_string()
    .into_bytes()
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the call site builds a literal parameters object"
)]
fn no_err_action(parameters: Value) -> Value {
    json!({
        "error": {"description": "XMO_NO_ERR"},
        "callbacks": [{"parameters": parameters}],
    })
}

fn error_action(description: &str) -> Value {
    json!({"error": {"description": description}})
}

fn req_body(request: &HttpRequest) -> Option<&str> {
    request
        .form
        .iter()
        .find_map(|(name, value)| (name == "req").then_some(value.as_str()))
}

fn non_utf8_login_reply() -> Vec<u8> {
    let mut body = br#"{"reply":{"error":{"description":"XMO_REQUEST_NO_ERR"},"actions":[{"error":{"description":"XMO_NO_ERR"},"callbacks":[{"parameters":{"id":7,"nonce":"ab"#.to_vec();
    body.push(0xFF);
    body.extend_from_slice(br#"cd"}}]}]}}"#);
    body
}

#[derive(Default)]
struct RecorderState {
    requests: Vec<HttpRequest>,
    instants: Vec<tokio::time::Instant>,
    responses: VecDeque<Result<HttpResponse, TransportError>>,
}

#[derive(Clone, Default)]
struct Recorder {
    state: Arc<Mutex<RecorderState>>,
}

impl Recorder {
    fn requests(&self) -> Vec<HttpRequest> {
        self.state.lock().expect("recorder lock").requests.clone()
    }

    fn instants(&self) -> Vec<tokio::time::Instant> {
        self.state.lock().expect("recorder lock").instants.clone()
    }
}

struct RecordingTransport {
    recorder: Recorder,
}

impl RecordingTransport {
    fn new(responses: Vec<Result<HttpResponse, TransportError>>) -> Self {
        Self {
            recorder: Recorder {
                state: Arc::new(Mutex::new(RecorderState {
                    requests: Vec::new(),
                    instants: Vec::new(),
                    responses: responses.into(),
                })),
            },
        }
    }

    fn recorder(&self) -> Recorder {
        self.recorder.clone()
    }
}

impl Transport for RecordingTransport {
    fn execute(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, TransportError>> {
        let response = {
            let mut state = self
                .recorder
                .state
                .lock()
                .expect("recording transport lock");
            state.instants.push(tokio::time::Instant::now());
            state.requests.push(request);
            state
                .responses
                .pop_front()
                .expect("recording transport response queue")
        };
        Box::pin(async move { response })
    }
}

struct SequenceNonceSource {
    values: VecDeque<u64>,
}

impl SequenceNonceSource {
    fn new(values: Vec<u64>) -> Self {
        Self {
            values: values.into(),
        }
    }
}

impl NonceSource for SequenceNonceSource {
    fn next(&mut self, _upper_exclusive: u64) -> u64 {
        self.values
            .pop_front()
            .expect("nonce sequence is exhausted")
    }
}

struct BoundaryNonceSource {
    values: VecDeque<u64>,
    uppers: Arc<Mutex<Vec<u64>>>,
}

impl BoundaryNonceSource {
    fn new(values: Vec<u64>) -> (Self, Arc<Mutex<Vec<u64>>>) {
        let uppers = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                values: values.into(),
                uppers: Arc::clone(&uppers),
            },
            uppers,
        )
    }
}

impl NonceSource for BoundaryNonceSource {
    fn next(&mut self, upper_exclusive: u64) -> u64 {
        self.uppers
            .lock()
            .expect("upper recorder lock")
            .push(upper_exclusive);
        self.values
            .pop_front()
            .expect("nonce sequence is exhausted")
    }
}

fn decoded_request(request: &HttpRequest) -> Value {
    let (name, value) = request.form.first().expect("one form field");
    assert_eq!(name, "req");
    serde_json::from_str(value).expect("req form field is JSON")
}

fn sent_requests(recorder: &Recorder) -> Vec<Value> {
    recorder.requests().iter().map(decoded_request).collect()
}

fn request_body(request: &Value) -> &Value {
    request.get("request").expect("request body is present")
}

#[tokio::test]
async fn api_login_sha512() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(fixture("login_success.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(client.session.id(), 12_345);
    assert_eq!(client.session.nonce(), SERVER_NONCE);
    assert_eq!(client.session.request_id(), 0);
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let body = request_body(requests.first().expect("one request"));
    assert_eq!(body.get("id").and_then(Value::as_i64), Some(0));
    assert_eq!(body.get("priority").and_then(Value::as_bool), Some(true));
    let actions = body
        .get("actions")
        .and_then(Value::as_array)
        .expect("actions array");
    assert_eq!(actions.len(), 1);
    let action = actions.first().expect("one action");
    assert_eq!(action.get("method").and_then(Value::as_str), Some("logIn"));
    assert_eq!(
        action
            .get("parameters")
            .and_then(|parameters| parameters.get("user"))
            .and_then(Value::as_str),
        Some(USER)
    );
    // Recompute the auth key from the configured credentials, the pre-login
    // server nonce, and the request id plus cnonce that reached the wire. The
    // login envelope is signed before the reply's nonce is stored, so the
    // credential hashes the empty string (`client.py:172-173,193-196`).
    let request_id = body
        .get("id")
        .and_then(Value::as_i64)
        .expect("request id is an integer");
    let cnonce = body
        .get("cnonce")
        .and_then(Value::as_u64)
        .expect("cnonce is an integer");
    assert_eq!(cnonce, NONCE);
    let password_hash = sha512_hex(CREDENTIAL);
    let credential = credential_sha512(USER, "", &password_hash);
    let expected_auth_key = auth_key_sha512(&credential, request_id, cnonce);
    let auth_key = body
        .get("auth-key")
        .and_then(Value::as_str)
        .expect("auth key is a string");
    assert_eq!(auth_key, expected_auth_key);
    assert_eq!(auth_key.len(), 128);
}

#[tokio::test]
async fn api_login_sha512_auth_key_value() {
    // Arrange — the login reply establishes the server nonce, so the read that
    // follows signs its credential with it.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_success.json")),
        ok_response(fixture("xpath_value.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321]),
    );

    // Act
    client.login().await.expect("login succeeds");
    client
        .get_value_by_xpath("Device/WiFi/Radios/Radio[@uid='1']/Status")
        .await
        .expect("read succeeds");

    // Assert
    assert_eq!(client.session.nonce(), SERVER_NONCE);
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 2);
    let body = request_body(requests.get(1).expect("the read is the second request"));
    let request_id = body
        .get("id")
        .and_then(Value::as_i64)
        .expect("request id is an integer");
    let cnonce = body
        .get("cnonce")
        .and_then(Value::as_u64)
        .expect("cnonce is an integer");
    assert_eq!(request_id, 1);
    assert_eq!(cnonce, 654_321);
    let password_hash = sha512_hex(CREDENTIAL);
    let credential = credential_sha512(USER, SERVER_NONCE, &password_hash);
    let expected_auth_key = auth_key_sha512(&credential, request_id, cnonce);
    assert_eq!(
        body.get("auth-key").and_then(Value::as_str),
        Some(expected_auth_key.as_str())
    );
}

#[tokio::test]
async fn api_login_auth_error() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(fixture("login_auth_error.json"))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Authentication(
            "XMO_AUTHENTICATION_ERR".to_owned()
        ))
    );
}

#[tokio::test]
async fn api_get_value_roundtrip() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(fixture("xpath_value.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client
        .get_value_by_xpath("Device/WiFi/Radios/Radio[@uid='1']/Status")
        .await;

    // Assert
    assert_eq!(result, Ok(json!("UP")));
    let requests = sent_requests(&recorder);
    let body = request_body(requests.first().expect("one request"));
    assert_eq!(body.get("id").and_then(Value::as_i64), Some(0));
    assert_eq!(body.get("priority").and_then(Value::as_bool), Some(false));
    let actions = body
        .get("actions")
        .and_then(Value::as_array)
        .expect("actions array");
    assert_eq!(actions.len(), 1);
    let action = actions.first().expect("one action");
    assert_eq!(
        action.get("method").and_then(Value::as_str),
        Some("getValue")
    );
    assert_eq!(
        action
            .get("options")
            .and_then(Value::as_object)
            .map(serde_json::Map::len),
        Some(0)
    );
}

#[tokio::test]
async fn read_top_level_string_is_decamelized() {
    // Arrange — one plural read whose three values are top-level strings: a
    // CamelCase word, an all-uppercase token and a timestamp carrying a space
    // (`client.py:217-230`).
    let reply = reply(
        "XMO_REQUEST_NO_ERR",
        vec![
            no_err_action(json!({"value": "Enabled"})),
            no_err_action(json!({"value": "UP"})),
            no_err_action(json!({"value": "2026-12-06 10:00:00"})),
        ],
    );
    let transport = RecordingTransport::new(vec![ok_response(reply)]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    let pairs = [
        ("state".to_owned(), "Device/State".to_owned()),
        ("status".to_owned(), "Device/Status".to_owned()),
        ("stamp".to_owned(), "Device/Time".to_owned()),
    ];

    // Act
    let result = client.get_values_by_xpaths(&pairs, None, false).await;

    // Assert
    assert_eq!(
        result,
        Ok(vec![
            ("state".to_owned(), json!("enabled")),
            ("status".to_owned(), json!("UP")),
            ("stamp".to_owned(), json!("2026-12-0610:00:00")),
        ])
    );
}

#[tokio::test]
async fn get_value_by_xpath_reserved_byte_encoding() {
    // Arrange — every printable ASCII byte, plus NUL, unit separator and DEL,
    // which have no printable form. The oracle keeps the RFC 3986 unreserved
    // bytes and the explicit safe set `/=[]'@"`; every other byte is `%XX`
    // with upper-case hex (`client.py:678`).
    let mut xpath: String = (0x20u8..=0x7e).map(char::from).collect();
    xpath.push('\u{0}');
    xpath.push('\u{1f}');
    xpath.push('\u{7f}');
    let printable = r#"%20%21"%23%24%25%26'%28%29%2A%2B%2C-./0123456789%3A%3B%3C=%3E%3F@ABCDEFGHIJKLMNOPQRSTUVWXYZ[%5C]%5E_%60abcdefghijklmnopqrstuvwxyz%7B%7C%7D~"#;
    let expected = format!("{printable}%00%1F%7F");
    let transport = RecordingTransport::new(vec![ok_response(fixture("xpath_value.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_value_by_xpath(&xpath).await;

    // Assert
    assert_eq!(result, Ok(json!("UP")));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let body = request_body(requests.first().expect("one request"));
    let action = body
        .get("actions")
        .and_then(Value::as_array)
        .and_then(|actions| actions.first())
        .expect("one action");
    assert_eq!(
        action.get("xpath").and_then(Value::as_str),
        Some(expected.as_str())
    );
}

#[tokio::test]
async fn get_value_by_xpath_replays_xpath_value() {
    // Arrange — the committed fixture is the oracle's one-action `getValue`
    // reply, so the read replays it and unwraps `parameters.value`.
    let transport = RecordingTransport::new(vec![ok_response(fixture("xpath_value.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_value_by_xpath("Device").await;

    // Assert
    assert_eq!(result, Ok(json!("UP")));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let body = request_body(requests.first().expect("one request"));
    let actions = body
        .get("actions")
        .and_then(Value::as_array)
        .expect("actions array");
    assert_eq!(actions.len(), 1);
    let action = actions.first().expect("one action");
    assert_eq!(
        action,
        &json!({
            "id": 0,
            "method": "getValue",
            "xpath": "Device",
            "options": {},
        })
    );
}

#[tokio::test]
async fn get_values_by_xpaths_mixed_errors() {
    // Arrange — the committed mixed reply carries one value and one suppressed
    // unknown path (`PT test_client_basic.py:1056`).
    let transport = RecordingTransport::new(vec![ok_response(fixture("xpaths_mixed_errors.json"))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    let xpaths = [
        ("mac".to_owned(), "Device/DeviceInfo/MACAddress".to_owned()),
        ("missing".to_owned(), "Device/Nope".to_owned()),
    ];

    // Act
    let result = client.get_values_by_xpaths(&xpaths, None, true).await;

    // Assert
    assert_eq!(
        result,
        Ok(vec![
            ("mac".to_owned(), json!("AA:BB:CC:DD:EE:FF")),
            ("missing".to_owned(), Value::Null),
        ])
    );
}

#[tokio::test]
async fn get_values_by_xpaths_suppression_requires_flag() {
    // Arrange — the same reply without `ignore_unknown_paths` raises on the
    // second action instead of returning null.
    let transport = RecordingTransport::new(vec![ok_response(fixture("xpaths_mixed_errors.json"))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    let xpaths = [
        ("mac".to_owned(), "Device/DeviceInfo/MACAddress".to_owned()),
        ("missing".to_owned(), "Device/Nope".to_owned()),
    ];

    // Act
    let result = client.get_values_by_xpaths(&xpaths, None, false).await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::UnknownPath("XMO_UNKNOWN_PATH_ERR".to_owned()))
    );
}

#[tokio::test]
async fn get_values_by_xpaths_action_order() {
    // Arrange — the reply carries one callback per action, in send order. The
    // keys sort the other way, so a map-ordered result would be reordered.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![
            no_err_action(json!({"value": "z"})),
            no_err_action(json!({"value": "a"})),
        ],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    let xpaths = [
        ("zulu".to_owned(), "Device/Zulu".to_owned()),
        ("alpha".to_owned(), "Device/Alpha".to_owned()),
    ];

    // Act
    let result = client.get_values_by_xpaths(&xpaths, None, false).await;

    // Assert
    assert_eq!(
        result,
        Ok(vec![
            ("zulu".to_owned(), json!("z")),
            ("alpha".to_owned(), json!("a")),
        ])
    );
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let actions = request_body(requests.first().expect("one request"))
        .get("actions")
        .and_then(Value::as_array)
        .expect("actions array");
    let wire = actions
        .iter()
        .map(|action| {
            (
                action.get("id").and_then(Value::as_u64),
                action.get("xpath").and_then(Value::as_str),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        wire,
        vec![
            (Some(0), Some("Device/Zulu")),
            (Some(1), Some("Device/Alpha")),
        ]
    );
}

#[tokio::test]
async fn get_values_by_xpaths_decamelizes_values() {
    // Arrange — the oracle passes every extracted value through
    // `humps.decamelize` (`client.py:228`), so each object key becomes
    // snake_case while a scalar nested in the object stays untouched.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({
            "value": {"DeviceInfo": {"MACAddress": "AA", "UpTime": 5}}
        }))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    let xpaths = [("info".to_owned(), "Device/DeviceInfo".to_owned())];

    // Act
    let result = client.get_values_by_xpaths(&xpaths, None, false).await;

    // Assert
    assert_eq!(
        result,
        Ok(vec![(
            "info".to_owned(),
            json!({"device_info": {"mac_address": "AA", "up_time": 5}}),
        )])
    );
}

#[expect(
    clippy::too_many_lines,
    reason = "the three options shapes are asserted in one recorded sequence"
)]
#[tokio::test]
async fn get_values_by_xpaths_options_capability_flags() {
    // Arrange — three two-value replies for the options, null-options and
    // absent-options calls.
    let success = || {
        reply(
            "XMO_REQUEST_NO_ERR",
            vec![
                no_err_action(json!({"value": "a"})),
                no_err_action(json!({"value": "b"})),
            ],
        )
    };
    let transport = RecordingTransport::new(vec![
        ok_response(success()),
        ok_response(success()),
        ok_response(success()),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321, 987_654]),
    );
    let xpaths = [
        ("first".to_owned(), "Device/First".to_owned()),
        ("second".to_owned(), "Device/Second".to_owned()),
    ];
    let options = json!({"capability-flags": {"interface": true}});

    // Act — the oracle sends `options if options else {}` (`client.py:679`).
    client
        .get_values_by_xpaths(&xpaths, Some(options.clone()), false)
        .await
        .expect("the options read succeeds");
    client
        .get_values_by_xpaths(&xpaths, Some(Value::Null), false)
        .await
        .expect("the null-options read succeeds");
    client
        .get_values_by_xpaths(&xpaths, None, false)
        .await
        .expect("the absent-options read succeeds");

    // Assert
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let options_of = |index: usize| {
        request_body(requests.get(index).expect("request is present"))
            .get("actions")
            .and_then(Value::as_array)
            .expect("actions array")
            .iter()
            .map(|action| action.get("options").cloned())
            .collect::<Vec<_>>()
    };
    assert_eq!(options_of(0), vec![Some(options.clone()), Some(options)]);
    assert_eq!(options_of(1), vec![Some(json!({})), Some(json!({}))]);
    assert_eq!(options_of(2), vec![Some(json!({})), Some(json!({}))]);
}

#[tokio::test]
async fn rest_mode_rejects_legacy_multi_read() {
    // Arrange — the REST mode comes from the config, before any request.
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );
    let xpaths = [("value".to_owned(), "Device/Status".to_owned())];

    // Act
    let result = client.get_values_by_xpaths(&xpaths, None, false).await;

    // Assert
    assert!(matches!(result, Err(ApiError::NotSupportedInRest(_))));
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn set_value_coercion_table() {
    // Arrange — the oracle sends `str(value)` in `parameters.value`
    // (`client.py:723`). Python spells a bool `True`/`False`, a null `None`,
    // an int in digits, a float through `repr` and a string verbatim.
    let transport =
        RecordingTransport::new(vec![ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new()))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    let pairs = [
        ("bool_true".to_owned(), json!(true)),
        ("bool_false".to_owned(), json!(false)),
        ("null".to_owned(), Value::Null),
        ("int".to_owned(), json!(42)),
        ("neg".to_owned(), json!(-7)),
        ("float".to_owned(), json!(1.0)),
        ("text".to_owned(), json!("hello")),
        ("empty".to_owned(), json!("")),
        ("utf8".to_owned(), json!("héllo")),
        ("i64_min".to_owned(), json!(i64::MIN)),
        ("i64_max".to_owned(), json!(i64::MAX)),
    ];

    // Act
    let result = client.set_values_by_xpaths(&pairs, None).await;

    // Assert
    assert!(result.is_ok());
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let actions = request_body(requests.first().expect("one request"))
        .get("actions")
        .and_then(Value::as_array)
        .expect("actions array");
    let values = actions
        .iter()
        .map(|action| action.pointer("/parameters/value").and_then(Value::as_str))
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        vec![
            Some("True"),
            Some("False"),
            Some("None"),
            Some("42"),
            Some("-7"),
            Some("1.0"),
            Some("hello"),
            Some(""),
            Some("héllo"),
            Some("-9223372036854775808"),
            Some("9223372036854775807"),
        ]
    );
}

#[tokio::test]
async fn set_value_by_xpath_posts_one_action() {
    // Arrange — the singular setter is the oracle's one-entry form of the
    // plural write (`client.py:690-697`), so it posts one `setValue` action
    // with id 0 and the `str(value)` coercion.
    let transport =
        RecordingTransport::new(vec![ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new()))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client
        .set_value_by_xpath("Device/WiFi/Radios/Radio[@uid='1']/Enable", &json!(true))
        .await;

    // Assert
    assert!(result.is_ok());
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let actions = request_body(requests.first().expect("one request"))
        .get("actions")
        .and_then(Value::as_array)
        .expect("actions array");
    assert_eq!(actions.len(), 1);
    let action = actions.first().expect("one action");
    assert_eq!(action.get("id").and_then(Value::as_u64), Some(0));
    assert_eq!(
        action.get("method").and_then(Value::as_str),
        Some("setValue")
    );
    assert_eq!(
        action.pointer("/parameters/value").and_then(Value::as_str),
        Some("True")
    );
}

#[expect(
    clippy::excessive_precision,
    clippy::unreadable_literal,
    reason = "the corpus literal is quoted verbatim from RT04 (`docs/spikes/04-floats.md`)"
)]
#[test]
fn python_float_repr_corpus() {
    // Arrange — RT04's named corpus (`docs/spikes/04-floats.md` §1) against the
    // pinned `serde_json` 1.0.155 formatter (zmij). F1–F4 match Python 3.15's
    // `float.__repr__`. `1e-7` does not: Rust spells `1e-7` where Python pads
    // the exponent to two digits (`1e-07`), so a float-bearing set payload is
    // semantic, not byte, exact for that value.
    let corpus = [
        (json!(1e20), "1e+20"),
        (json!(1.0), "1.0"),
        (json!(-0.0), "-0.0"),
        (
            json!(0.123456789012345678901234567890),
            "0.12345678901234568",
        ),
        (json!(1e-7), "1e-7"),
    ];

    // Act and Assert
    for (value, expected) in corpus {
        assert_eq!(python_str(&value), expected);
    }
}

#[tokio::test]
async fn set_values_action_order() {
    // Arrange — two writes whose xpaths sort the other way, so a map-ordered
    // batch would reorder them.
    let transport =
        RecordingTransport::new(vec![ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new()))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    let pairs = [
        ("Device/Zulu".to_owned(), json!(1)),
        ("Device/Alpha".to_owned(), json!(2)),
    ];

    // Act
    let result = client.set_values_by_xpaths(&pairs, None).await;

    // Assert
    assert!(result.is_ok());
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let actions = request_body(requests.first().expect("one request"))
        .get("actions")
        .and_then(Value::as_array)
        .expect("actions array");
    let wire = actions
        .iter()
        .map(|action| {
            (
                action.get("id").and_then(Value::as_u64),
                action.get("method").and_then(Value::as_str),
                action.get("xpath").and_then(Value::as_str),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        wire,
        vec![
            (Some(0), Some("setValue"), Some("Device/Zulu")),
            (Some(1), Some("setValue"), Some("Device/Alpha")),
        ]
    );
}

#[expect(
    clippy::too_many_lines,
    reason = "one plural read and one plural write share a single recorded sequence"
)]
#[tokio::test]
async fn value_suite_decoded_req() {
    // Arrange — one plural read and one plural write, each recorded as the
    // single `req` form field. The read pairs carry an xpath that needs no
    // escaping and one whose `&` becomes `%26`; the write coerces a JSON bool
    // through `str()` (`client.py:678,723`).
    let read_reply = reply(
        "XMO_REQUEST_NO_ERR",
        vec![
            no_err_action(json!({"value": "UP"})),
            no_err_action(json!({"value": "Home"})),
        ],
    );
    let transport = RecordingTransport::new(vec![
        ok_response(read_reply),
        ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new())),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321]),
    );
    let options = json!({"capability-flags": {"interface": true}});
    let read_pairs = [
        (
            "radio".to_owned(),
            "Device/WiFi/Radio[@uid='1']/Status".to_owned(),
        ),
        ("ssid".to_owned(), "Device/WiFi/SSID&Label".to_owned()),
    ];
    let write_pairs = [("Device/WiFi/Radio[@uid='1']/Enable".to_owned(), json!(true))];

    // Act
    let read = client
        .get_values_by_xpaths(&read_pairs, Some(options.clone()), false)
        .await;
    let write = client.set_values_by_xpaths(&write_pairs, None).await;

    // Assert — the results first, then each decoded `req` field.
    assert_eq!(
        read,
        Ok(vec![
            ("radio".to_owned(), json!("UP")),
            ("ssid".to_owned(), json!("home")),
        ])
    );
    assert!(write.is_ok());
    let decoded = recorder
        .requests()
        .iter()
        .map(decoded_request)
        .collect::<Vec<_>>();
    assert_eq!(decoded.len(), 2);
    assert_eq!(
        request_body(decoded.first().expect("the read request")).get("actions"),
        Some(&json!([
            {
                "id": 0,
                "method": "getValue",
                "xpath": "Device/WiFi/Radio[@uid='1']/Status",
                "options": options,
            },
            {
                "id": 1,
                "method": "getValue",
                "xpath": "Device/WiFi/SSID%26Label",
                "options": {"capability-flags": {"interface": true}},
            },
        ]))
    );
    assert_eq!(
        request_body(decoded.get(1).expect("the write request")).get("actions"),
        Some(&json!([
            {
                "id": 0,
                "method": "setValue",
                "xpath": "Device/WiFi/Radio[@uid='1']/Enable",
                "parameters": {"value": "True"},
                "options": {},
            },
        ]))
    );
}

#[tokio::test]
async fn set_value_container_uses_compact_json() {
    // Arrange — Python `str([1, 2])` is `"[1, 2]"` and `str({"a": 1})` is
    // `"{'a': 1}"` (a spaced `repr` with single quotes). The pinned
    // `serde_json` Display writes compact JSON instead: a recorded semantic
    // divergence. No oracle surface accepts a container as a set value.
    let transport =
        RecordingTransport::new(vec![ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new()))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    let pairs = [
        ("list".to_owned(), json!([1, 2])),
        ("map".to_owned(), json!({"a": 1})),
    ];

    // Act
    let result = client.set_values_by_xpaths(&pairs, None).await;

    // Assert
    assert!(result.is_ok());
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let actions = request_body(requests.first().expect("one request"))
        .get("actions")
        .and_then(Value::as_array)
        .expect("actions array");
    let values = actions
        .iter()
        .map(|action| action.pointer("/parameters/value").and_then(Value::as_str))
        .collect::<Vec<_>>();
    assert_eq!(values, vec![Some("[1,2]"), Some("{\"a\":1}")]);
}

#[tokio::test]
async fn set_values_options_capability_flags() {
    // Arrange — three replies for the options, null-options and absent-options
    // calls.
    let success = || reply("XMO_REQUEST_NO_ERR", Vec::new());
    let transport = RecordingTransport::new(vec![
        ok_response(success()),
        ok_response(success()),
        ok_response(success()),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321, 987_654]),
    );
    let pairs = [
        ("first".to_owned(), json!(1)),
        ("second".to_owned(), json!(2)),
    ];
    let options = json!({"capability-flags": {"interface": true}});

    // Act — the oracle sends `options if options else {}` (`client.py:724`).
    client
        .set_values_by_xpaths(&pairs, Some(options.clone()))
        .await
        .expect("the options write succeeds");
    client
        .set_values_by_xpaths(&pairs, Some(Value::Null))
        .await
        .expect("the null-options write succeeds");
    client
        .set_values_by_xpaths(&pairs, None)
        .await
        .expect("the absent-options write succeeds");

    // Assert
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let options_of = |index: usize| {
        request_body(requests.get(index).expect("request is present"))
            .get("actions")
            .and_then(Value::as_array)
            .expect("actions array")
            .iter()
            .map(|action| action.get("options").cloned())
            .collect::<Vec<_>>()
    };
    assert_eq!(options_of(0), vec![Some(options.clone()), Some(options)]);
    assert_eq!(options_of(1), vec![Some(json!({})), Some(json!({}))]);
    assert_eq!(options_of(2), vec![Some(json!({})), Some(json!({}))]);
}

#[tokio::test]
async fn set_values_relogin_layer() {
    // Arrange — the write returns an invalid session, then the re-login
    // succeeds, then the retried write succeeds. The oracle decorates
    // `set_values_by_xpaths` with the same auth layer as the reads
    // (`client.py:699-709`).
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new())),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );
    let pairs = [("value".to_owned(), json!("UP"))];

    // Act
    let result = client.set_values_by_xpaths(&pairs, None).await;

    // Assert
    assert!(result.is_ok());
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    assert_eq!(
        requests
            .get(1)
            .and_then(|request| request_body(request).pointer("/actions/0/method"))
            .and_then(Value::as_str),
        Some("logIn")
    );
    let retried = request_body(
        requests
            .get(2)
            .expect("the third request is the retried write"),
    );
    assert_eq!(
        retried.pointer("/actions/0/method").and_then(Value::as_str),
        Some("setValue")
    );
    assert_eq!(
        retried
            .pointer("/actions/0/parameters/value")
            .and_then(Value::as_str),
        Some("UP")
    );
    assert_eq!(
        retried.get("session-id").and_then(Value::as_i64),
        Some(12_345)
    );
}

#[tokio::test]
async fn rest_mode_rejects_legacy_set() {
    // Arrange — the REST mode comes from the config, before any request.
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );
    let pairs = [("value".to_owned(), json!("UP"))];

    // Act
    let multi = client.set_values_by_xpaths(&pairs, None).await;
    let single = client
        .set_value_by_xpath("Device/Status", &json!("UP"))
        .await;

    // Assert
    assert!(matches!(multi, Err(ApiError::NotSupportedInRest(_))));
    assert!(matches!(single, Err(ApiError::NotSupportedInRest(_))));
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn device_info_aggregate_fixture() {
    // Arrange — the committed aggregate `getValue Device/DeviceInfo` reply.
    // The pinned walker renames the wire `DeviceInfo` object to `device_info`,
    // so the model deserializes from that inner object.
    let transport = RecordingTransport::new(vec![ok_response(fixture("device_info.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_device_info().await;

    // Assert
    let device = result.expect("the aggregate fixture parses");
    assert_eq!(device.mac_address.as_deref(), Some("01:23:45:67:89:AB"));
    assert_eq!(device.model_name, Some(json!("FAST3896_CUSTOM")));
    assert_eq!(
        device.software_version.as_deref(),
        Some("FAST3896_CUSTOM_sw12.34.56.78i-9")
    );
    assert_eq!(device.manufacturer, Some(json!("Sagemcom")));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn device_info_fallback_partial() {
    // Arrange — the aggregate path reports an unknown path, so the read falls
    // back to the six leaves. The second reply suppresses the missing
    // `ModelNumber` action (the TalkTalk F5364 firmware) and leaves its value
    // null (`client.py:773-786`).
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("xpath_unknown_path_error.json")),
        ok_response(fixture("device_info_fallback_partial.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321]),
    );

    // Act
    let result = client.get_device_info().await;

    // Assert — `model_name` mirrors `ModelNumber`, which this firmware lacks.
    let device = result.expect("the fallback fixture parses");
    assert_eq!(device.mac_address.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
    assert_eq!(device.model_name, None);
    assert_eq!(device.model_number, Some(json!("F5364")));
    assert_eq!(device.product_class.as_deref(), Some("F5364"));
    assert_eq!(device.serial_number.as_deref(), Some("SN123456789"));
    assert_eq!(device.software_version.as_deref(), Some("1.2.3"));
    assert_eq!(device.manufacturer, Some(json!("Sagemcom")));
    assert_eq!(recorder.requests().len(), 2);
}

#[tokio::test]
async fn device_info_fallback_missing_mac_fails() {
    // Arrange — the aggregate path is unknown and the fallback reply carries a
    // null MAC. The oracle's guard is fallback-only, so this must fail
    // (`client.py:788-790`).
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("xpath_unknown_path_error.json")),
        ok_response(reply(
            "XMO_REQUEST_NO_ERR",
            vec![
                no_err_action(json!({"value": null})),
                no_err_action(json!({"value": "F5364"})),
                no_err_action(json!({"value": "F5364"})),
                no_err_action(json!({"value": "F5364"})),
                no_err_action(json!({"value": "SN123456789"})),
                no_err_action(json!({"value": "1.2.3"})),
            ],
        )),
    ]);
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321]),
    );

    // Act
    let result = client.get_device_info().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::UnknownPath(
            "Device/DeviceInfo/MACAddress is not available".to_owned()
        ))
    );
}

#[tokio::test]
async fn device_info_aggregate_keeps_nested_software_version() {
    // Arrange — the aggregate reply carries the walked `device_info` object, so
    // its nested software string is untouched.
    let aggregate_reply = reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({
            "value": {"DeviceInfo": {
                "MACAddress": "01:23:45:67:89:AB",
                "Manufacturer": "Sagemcom",
                "ModelName": "FAST3896",
                "ModelNumber": "FAST3896",
                "ProductClass": "FAST3896",
                "SerialNumber": "DM2229121000037",
                "SoftwareVersion": "FAST3896_CUSTOM_sw12.34.56.78i-9",
            }}
        }))],
    );
    let transport = RecordingTransport::new(vec![ok_response(aggregate_reply)]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let device = client
        .get_device_info()
        .await
        .expect("the aggregate read succeeds");

    // Assert
    assert_eq!(
        device,
        DeviceInfo {
            mac_address: Some("01:23:45:67:89:AB".to_owned()),
            serial_number: Some("DM2229121000037".to_owned()),
            manufacturer: Some(json!("Sagemcom")),
            model_name: Some(json!("FAST3896")),
            model_number: Some(json!("FAST3896")),
            software_version: Some("FAST3896_CUSTOM_sw12.34.56.78i-9".to_owned()),
            product_class: Some("FAST3896".to_owned()),
            ..DeviceInfo::default()
        }
    );
}

#[tokio::test]
async fn device_info_fallback_decamelizes_top_level_software_version() {
    // Arrange — the aggregate path is unknown, so the read falls back to the six
    // top-level leaves; the oracle decamelizes the software value itself
    // (`client.py:217-230`).
    let fallback_reply = reply(
        "XMO_REQUEST_NO_ERR",
        vec![
            no_err_action(json!({"value": "01:23:45:67:89:AB"})),
            no_err_action(json!({"value": "FAST3896"})),
            no_err_action(json!({"value": "FAST3896"})),
            no_err_action(json!({"value": "FAST3896"})),
            no_err_action(json!({"value": "DM2229121000037"})),
            no_err_action(json!({"value": "FAST3896_CUSTOM_sw12.34.56.78i-9"})),
        ],
    );
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("xpath_unknown_path_error.json")),
        ok_response(fallback_reply),
    ]);
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321]),
    );

    // Act
    let device = client
        .get_device_info()
        .await
        .expect("the fallback read succeeds");

    // Assert — the top-level software value is decamelized.
    assert_eq!(
        device,
        DeviceInfo {
            mac_address: Some("01:23:45:67:89:AB".to_owned()),
            serial_number: Some("DM2229121000037".to_owned()),
            manufacturer: Some(json!("Sagemcom")),
            model_name: Some(json!("FAST3896")),
            model_number: Some(json!("FAST3896")),
            software_version: Some("fast3896__custo_m_sw12.34.56.78i-9".to_owned()),
            product_class: Some("FAST3896".to_owned()),
            ..DeviceInfo::default()
        }
    );
}

#[tokio::test]
async fn device_info_relogin_retries_once() {
    // Arrange — the aggregate read reports an invalid session. The oracle
    // decorates `get_device_info` with the same one-re-login auth layer as the
    // reads (`client.py:732-742`), so the read logs in once and retries.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(fixture("device_info.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321, 987_654]),
    );

    // Act
    let result = client.get_device_info().await;

    // Assert — the login sits between the two reads, and the retried read
    // carries the fresh session id.
    let device = result.expect("the retried read succeeds");
    assert_eq!(device.mac_address.as_deref(), Some("01:23:45:67:89:AB"));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let methods = requests
        .iter()
        .map(|request| {
            request_body(request)
                .pointer("/actions/0/method")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        methods,
        vec![
            Some("getValue".to_owned()),
            Some("logIn".to_owned()),
            Some("getValue".to_owned()),
        ]
    );
    assert_eq!(
        request_body(requests.get(2).expect("the retried read"))
            .get("session-id")
            .and_then(Value::as_i64),
        Some(12_345)
    );
}

#[tokio::test]
async fn device_info_rest_device_payload() {
    // Arrange — a 200 JSON `/api/v1/device` reply. The payload fields map
    // explicitly; the model name fills the name, number and product class
    // (`client.py:745-768`).
    let payload = json!([{
        "device": {
            "wan_mac_address": "AA:BB:CC:DD:EE:FF",
            "serialnumber": "SN1",
            "modelname": "X",
            "hardware_version": "1",
            "uptime": 10,
            "firstusedate": "2024-01-01",
            "numberofboots": 3,
            "running": {"version": "2.0"},
        }
    }])
    .to_string();
    let transport = RecordingTransport::new(vec![response(
        200,
        &[("content-type", "application/json")],
        payload.as_bytes(),
    )]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_device_info().await;

    // Assert
    let device = result.expect("the REST payload maps");
    assert_eq!(device.mac_address.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
    assert_eq!(device.serial_number.as_deref(), Some("SN1"));
    assert_eq!(device.model_name, Some(json!("X")));
    assert_eq!(device.model_number, Some(json!("X")));
    assert_eq!(device.product_class.as_deref(), Some("X"));
    assert_eq!(device.software_version.as_deref(), Some("2.0"));
    assert_eq!(device.hardware_version.as_deref(), Some("1"));
    assert_eq!(device.manufacturer, Some(json!("Sagemcom")));
    assert_eq!(device.up_time, Some(10));
    assert_eq!(device.first_use_date.as_deref(), Some("2024-01-01"));
    assert_eq!(device.reboot_count, Some(3));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn device_info_rest_missing_mac_is_allowed() {
    // Arrange — the REST branch does not enforce the MAC, unlike the legacy
    // fallback (`client.py:745-768`).
    let payload = json!([{
        "device": {
            "serialnumber": "SN1",
            "modelname": "X",
            "running": {"version": "2.0"},
        }
    }])
    .to_string();
    let transport = RecordingTransport::new(vec![response(
        200,
        &[("content-type", "application/json")],
        payload.as_bytes(),
    )]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_device_info().await;

    // Assert
    let device = result.expect("a missing WAN MAC is allowed over REST");
    assert_eq!(device.mac_address, None);
    assert_eq!(device.serial_number.as_deref(), Some("SN1"));
}

#[tokio::test]
async fn rest_device_info_non_array_is_unknown() {
    // Arrange — an object carrying a `"0"` key is not the expected array
    // payload, so the read must not treat it as one (`client.py:745-768`).
    let payload = json!({"0": {"device": {"serialnumber": "SN1"}}}).to_string();
    let transport = RecordingTransport::new(vec![json_response(&payload)]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_device_info().await;

    // Assert
    assert!(matches!(result, Err(ApiError::Unknown(_))));
}

#[tokio::test]
async fn rest_device_204_is_unknown() {
    // Arrange — the oracle returns `None` for a 204 (`client.py:384-386`), and
    // the typed device read maps that empty body to `Unknown` because it has
    // no `device` object.
    let transport = RecordingTransport::new(vec![response(204, &[], b"")]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_device_info().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Unknown(
            "Invalid response from /api/v1/device".to_owned()
        ))
    );
}

#[tokio::test]
async fn hosts_fixture() {
    // Arrange — the committed `getValue Device/Hosts/Hosts` reply. The oracle
    // asks for the interface capability flag and walks the returned list with
    // the pinned decamelizer (`client.py:228`).
    let transport = RecordingTransport::new(vec![ok_response(fixture("hosts.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_hosts(false).await;

    // Assert — the first host's walked fields.
    let devices = result.expect("the hosts fixture parses");
    assert_eq!(devices.len(), 2);
    let first = devices.first().expect("the first host");
    assert_eq!(first.uid, Some(1));
    assert_eq!(first.alias.as_deref(), Some("cpe-1"));
    assert_eq!(first.phys_address.as_deref(), Some("11:22:33:AA:BB:CC"));
    assert_eq!(first.active, Some(false));
    assert_eq!(first.interface_type.as_deref(), Some("Ethernet"));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let action = request_body(requests.first().expect("one request"))
        .get("actions")
        .and_then(Value::as_array)
        .and_then(|actions| actions.first())
        .expect("one action");
    assert_eq!(
        action.get("xpath").and_then(Value::as_str),
        Some("Device/Hosts/Hosts")
    );
    assert_eq!(
        action.get("options"),
        Some(&json!({"capability-flags": {"interface": true}}))
    );
}

#[tokio::test]
async fn hosts_active_filter() {
    // Arrange — both committed hosts carry `"Active": false` (the second host
    // at `hosts.json` is inactive too), so the active-only filter drops every
    // row (`client.py:821-823`).
    let transport = RecordingTransport::new(vec![ok_response(fixture("hosts.json"))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_hosts(true).await;

    // Assert
    let devices = result.expect("the filtered read succeeds");
    assert!(
        devices.is_empty(),
        "both fixture hosts are inactive, so none survives the filter"
    );
}

#[tokio::test]
async fn port_mappings_synthetic() {
    // Arrange — the synthesized fixture is the walked
    // `Device/NAT/PortMappings` value (`models.py:132-167`). The oracle has no
    // capture, so the fixture is labelled `oracle: false`.
    let mappings: Value =
        serde_json::from_slice(&fixture("port_mappings_synthetic.json")).expect("fixture is JSON");
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"value": mappings}))],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_port_mappings().await;

    // Assert
    let port_mappings = result.expect("the synthesized fixture parses");
    assert_eq!(port_mappings.len(), 2);
    let first = port_mappings.first().expect("the first mapping");
    assert_eq!(first.uid, 1);
    assert!(first.enable);
    assert_eq!(first.external_port, Some(8080));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    assert_eq!(
        request_body(requests.first().expect("one request"))
            .pointer("/actions/0/xpath")
            .and_then(Value::as_str),
        Some("Device/NAT/PortMappings")
    );
}

#[tokio::test]
async fn port_mappings_relogin_retries_once() {
    // Arrange — the read reports an invalid session. The oracle decorates
    // `get_port_mappings` with the one-re-login auth layer (`client.py:836-846`),
    // so the read logs in once and retries once.
    let mappings: Value =
        serde_json::from_slice(&fixture("port_mappings_synthetic.json")).expect("fixture is JSON");
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(reply(
            "XMO_REQUEST_NO_ERR",
            vec![no_err_action(json!({"value": mappings}))],
        )),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );

    // Act
    let result = client.get_port_mappings().await;

    // Assert — the login sits between the two reads, and the retried read
    // carries the fresh session id.
    let port_mappings = result.expect("the retried read succeeds");
    assert_eq!(port_mappings.len(), 2);
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let methods = requests
        .iter()
        .map(|request| {
            request_body(request)
                .pointer("/actions/0/method")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        methods,
        vec![
            Some("getValue".to_owned()),
            Some("logIn".to_owned()),
            Some("getValue".to_owned()),
        ]
    );
    assert_eq!(
        request_body(requests.get(2).expect("the retried read"))
            .get("session-id")
            .and_then(Value::as_i64),
        Some(12_345)
    );
}

#[tokio::test]
async fn port_mapping_missing_uid_fails() {
    // Arrange — `uid` is required on the model, so a mapping without it is a
    // protocol error (`models.py:132-167`).
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"value": [
            {"enable": true, "external_port": 8080}
        ]}))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_port_mappings().await;

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[tokio::test]
async fn rest_port_mappings_not_supported() {
    // Arrange — the oracle's `__ensure_legacy_api` rejects this read in REST
    // mode (`client.py:587-592`).
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_port_mappings().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::NotSupportedInRest(
            "get_port_mappings is not available with REST API mode".to_owned()
        ))
    );
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn rest_hosts_home_wireless_ethernet() {
    // Arrange — a 200 `/api/v1/home` reply whose two interface lists map
    // explicitly, the list supplying the interface type
    // (`client.py:450-503,810-816`).
    let payload = json!([{
        "wirelessListDevice": [{"id": 1, "macAddress": "AA", "active": true}],
        "ethernetListDevice": [
            {"id": 2, "macAddress": "BB", "isActive": "false", "interfaceType": "Ethernet"}
        ],
    }])
    .to_string();
    let transport = RecordingTransport::new(vec![json_response(&payload)]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the home payload maps");
    assert_eq!(devices.len(), 2);
    let wireless = devices.first().expect("the wireless host");
    assert_eq!(wireless.uid, Some(1));
    assert_eq!(wireless.phys_address.as_deref(), Some("AA"));
    assert_eq!(wireless.interface_type.as_deref(), Some("wifi"));
    assert_eq!(wireless.active, Some(true));
    let ethernet = devices.get(1).expect("the ethernet host");
    assert_eq!(ethernet.uid, Some(2));
    assert_eq!(ethernet.phys_address.as_deref(), Some("BB"));
    assert_eq!(ethernet.interface_type.as_deref(), Some("ethernet"));
    assert_eq!(ethernet.active, Some(false));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn rest_hosts_home_unsupported_falls_back() {
    // Arrange — a 404 home endpoint is unsupported, so the read falls back to
    // `/api/v1/hosts` (`client.py:810-820`).
    let hosts = json!([{"id": 3, "macAddress": "CC"}]).to_string();
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        json_response(&hosts),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the hosts fallback maps");
    assert_eq!(devices.len(), 1);
    assert_eq!(devices.first().and_then(|device| device.uid), Some(3));
    let urls = recorder
        .requests()
        .iter()
        .map(|request| request.url.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        urls,
        vec![
            "http://192.168.1.1/api/v1/home".to_owned(),
            "http://192.168.1.1/api/v1/hosts".to_owned(),
        ]
    );
}

#[tokio::test]
async fn rest_hosts_home_empty_shape_falls_back() {
    // Arrange — a home reply without either interface list carries no hosts,
    // so the read falls back (`client.py:481-503,818-820`).
    let home = json!([{"unexpected": "shape"}]).to_string();
    let hosts = json!([{"id": 3, "macAddress": "CC"}]).to_string();
    let transport = RecordingTransport::new(vec![json_response(&home), json_response(&hosts)]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the hosts fallback maps");
    assert_eq!(devices.len(), 1);
    assert_eq!(recorder.requests().len(), 2);
}

#[tokio::test]
async fn rest_hosts_home_204_falls_back() {
    // Arrange — a 204 home reply has no payload to parse, so the read falls
    // back (`client.py:810-820`).
    let hosts = json!([{"id": 3, "macAddress": "CC"}]).to_string();
    let transport = RecordingTransport::new(vec![response(204, &[], b""), json_response(&hosts)]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the hosts fallback maps");
    assert_eq!(devices.len(), 1);
    assert_eq!(recorder.requests().len(), 2);
}

#[tokio::test]
async fn rest_hosts_home_text_falls_back() {
    // Arrange — a home reply that is not JSON decodes as text, which carries
    // no host lists, so the read falls back (`client.py:384-391,810-820`).
    let hosts = json!([{"id": 3, "macAddress": "CC"}]).to_string();
    let transport = RecordingTransport::new(vec![
        response(200, &[("content-type", "text/plain")], b"not json"),
        json_response(&hosts),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the hosts fallback maps");
    assert_eq!(devices.len(), 1);
    assert_eq!(recorder.requests().len(), 2);
}

#[tokio::test]
async fn rest_hosts_direct_payload() {
    // Arrange — the fallback payload is a dict whose `hosts` list holds the
    // entries (`client.py:505-526`).
    let home = json!([{"unexpected": "shape"}]).to_string();
    let hosts =
        json!({"hosts": [{"id": 4, "macAddress": "DD", "friendlyname": "Phone"}]}).to_string();
    let transport = RecordingTransport::new(vec![json_response(&home), json_response(&hosts)]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the dict payload maps");
    let device = devices.first().expect("the one host");
    assert_eq!(device.uid, Some(4));
    assert_eq!(device.user_host_name.as_deref(), Some("Phone"));
}

#[tokio::test]
async fn rest_hosts_204_is_unknown() {
    // Arrange — a 204 hosts fallback carries no payload, which the oracle
    // rejects as an unknown response (`client.py:505-526,819-820`).
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        response(204, &[], b""),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Unknown(
            "Invalid response from /api/v1/hosts".to_owned()
        ))
    );
    assert_eq!(recorder.requests().len(), 2);
}

#[tokio::test]
async fn rest_hosts_home_401_does_not_fall_back() {
    // Arrange — only a 400 or 404 home reply falls back; an unauthorized one
    // propagates and never triggers the re-login layer
    // (`client.py:810-816`).
    let transport = RecordingTransport::new(vec![status_response(401, "unauthorized body")]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Unauthorized("unauthorized body".to_owned()))
    );
    assert_eq!(recorder.requests().len(), 1);
    assert_eq!(count_rest_logins(&recorder), 0);
}

#[tokio::test]
async fn rest_hosts_home_bad_request_domain_falls_back() {
    // Arrange — a 400 whose `exception.domain` names `/api/v1/home` is an
    // unsupported endpoint, so the hosts fallback runs
    // (`client.py:528-542,810-816`).
    let body = r#"{"exception":{"domain":"/api/v1/home"}}"#;
    let hosts = json!([{"id": 3, "macAddress": "CC"}]).to_string();
    let transport =
        RecordingTransport::new(vec![status_response(400, body), json_response(&hosts)]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the home rejection falls back");
    assert_eq!(devices.len(), 1);
    assert_eq!(recorder.requests().len(), 2);

    // A 400 naming another domain is not an unsupported endpoint, so it
    // propagates unchanged.
    let other = r#"{"exception":{"domain":"/api/v1/other"}}"#;
    let transport = RecordingTransport::new(vec![status_response(400, other)]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    assert_eq!(result, Err(ApiError::BadRequest(other.to_owned())));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn rest_hosts_active_filter_keeps_active() {
    // Arrange — the active filter keeps only the rows whose `active` field is
    // true (`client.py:822-823`).
    let payload = json!([{
        "wirelessListDevice": [
            {"id": 1, "macAddress": "AA", "active": true},
            {"id": 2, "macAddress": "BB", "active": false},
        ],
    }])
    .to_string();
    let transport = RecordingTransport::new(vec![json_response(&payload)]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(true).await;

    // Assert
    let devices = result.expect("the filtered read succeeds");
    assert_eq!(devices.len(), 1);
    assert_eq!(devices.first().and_then(|device| device.uid), Some(1));
}

#[tokio::test]
async fn rest_hosts_home_boolean_coercion() {
    // Arrange — the oracle coerces the mixed boolean spellings a firmware
    // sends: a missing or null value is true, a number is true unless zero, a
    // string is true only for its five tokens, and any other value is true
    // (`client.py:437-448`).
    let payload = json!([{
        "wirelessListDevice": [
            {"id": 1, "active": 2},
            {"id": 2, "active": 0},
            {"id": 3, "active": "up"},
            {"id": 4, "active": null},
            {"id": 5, "active": {}},
            {"id": 6},
        ],
    }])
    .to_string();
    let transport = RecordingTransport::new(vec![json_response(&payload)]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the mixed booleans coerce");
    let actives = devices
        .iter()
        .map(|device| device.active)
        .collect::<Vec<_>>();
    assert_eq!(
        actives,
        vec![
            Some(true),
            Some(false),
            Some(true),
            Some(true),
            Some(true),
            Some(true),
        ]
    );
}

#[tokio::test]
async fn rest_hosts_home_payload_variants() {
    // Arrange — the home payload may be the object itself, and an interface
    // key that is not a list is ignored (`client.py:481-496`).
    let payload = json!({
        "wirelessListDevice": [{"id": 1, "macAddress": "AA"}],
        "ethernetListDevice": "not a list",
    })
    .to_string();
    let transport = RecordingTransport::new(vec![json_response(&payload)]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the object payload maps");
    assert_eq!(devices.len(), 1);
    let device = devices.first().expect("the wireless host");
    assert_eq!(device.uid, Some(1));
    assert_eq!(device.interface_type.as_deref(), Some("wifi"));
    assert_eq!(recorder.requests().len(), 1);

    // An empty array carries no home object, so the read falls back.
    let hosts = json!([{"id": 3, "macAddress": "CC"}]).to_string();
    let transport = RecordingTransport::new(vec![json_response("[]"), json_response(&hosts)]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    assert_eq!(result.expect("the fallback maps").len(), 1);
}

#[tokio::test]
async fn rest_hosts_interface_detection() {
    // Arrange — the direct list supplies no interface type, so each entry's
    // first interface-ish key is normalised, and a non-object entry is
    // dropped (`client.py:450-468,505-526`).
    let hosts = json!([
        {"id": 5, "connectionType": "Wireless"},
        {"id": 6, "type": "eth0"},
        {"id": 7, "interface": "Bluetooth"},
        "junk",
    ])
    .to_string();
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        json_response(&hosts),
    ]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the direct list maps");
    let interfaces = devices
        .iter()
        .map(|device| device.interface_type.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(
        interfaces,
        vec![Some("wifi"), Some("ethernet"), Some("Bluetooth")]
    );
}

#[tokio::test]
async fn rest_hosts_dict_payload_shapes() {
    // Arrange — a dict list key that is not a list is an unknown response
    // (`client.py:505-526`).
    let invalid = json!({"hosts": "not a list"}).to_string();
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        json_response(&invalid),
    ]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Unknown(
            "Invalid response from /api/v1/hosts".to_owned()
        ))
    );

    // A null first key is skipped in favour of the next present list
    // (`client.py:429-435,511-522`).
    let nested = json!({"hosts": null, "devices": [{"id": 9, "macAddress": "EE"}]}).to_string();
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        json_response(&nested),
    ]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert
    let devices = result.expect("the later list maps");
    assert_eq!(devices.len(), 1);
    assert_eq!(devices.first().and_then(|device| device.uid), Some(9));
}

#[tokio::test]
async fn hosts_relogin_retries_once() {
    // Arrange — the first hosts read reports an invalid session. The oracle
    // decorates `get_hosts` with the one-re-login auth layer
    // (`client.py:809-813`), so the read logs in once and retries.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(fixture("hosts.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321, 987_654]),
    );

    // Act
    let result = client.get_hosts(false).await;

    // Assert — the login sits between the two reads, and the retried read
    // carries the fresh session id.
    let devices = result.expect("the retried read succeeds");
    assert_eq!(devices.len(), 2);
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let methods = requests
        .iter()
        .map(|request| {
            request_body(request)
                .pointer("/actions/0/method")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        methods,
        vec![
            Some("getValue".to_owned()),
            Some("logIn".to_owned()),
            Some("getValue".to_owned()),
        ]
    );
    assert_eq!(
        request_body(requests.get(2).expect("the retried read"))
            .get("session-id")
            .and_then(Value::as_i64),
        Some(12_345)
    );
}

#[tokio::test]
async fn api_logout_legacy() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply("XMO_REQUEST_NO_ERR", vec![]))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    client.session.store_login(12_345, "abcdef1234567890");
    let _ = client.session.next_request_id(false);

    // Act
    let result = client.logout().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(client.session.id(), -1);
    assert_eq!(client.session.nonce(), "");
    assert_eq!(client.session.request_id(), -1);
    let requests = sent_requests(&recorder);
    let body = request_body(requests.first().expect("one request"));
    assert_eq!(body.get("priority").and_then(Value::as_bool), Some(false));
    let actions = body
        .get("actions")
        .and_then(Value::as_array)
        .expect("actions array");
    assert_eq!(actions, &vec![json!({"id": 0, "method": "logOut"})]);
}

#[tokio::test]
async fn api_http_400_maps_to_bad_request() {
    // Arrange
    let transport = RecordingTransport::new(vec![status_response(400, "bad request body")]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::BadRequest("bad request body".to_owned()))
    );
}

#[tokio::test]
async fn api_legacy_401_maps_to_unknown() {
    // Arrange
    let transport = RecordingTransport::new(vec![status_response(401, "unauthorized body")]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Unknown("unauthorized body".to_owned()))
    );
}

#[tokio::test]
async fn api_http_404_maps_to_unsupported_host() {
    // Arrange
    let transport = RecordingTransport::new(vec![status_response(404, "missing endpoint")]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::UnsupportedHost("missing endpoint".to_owned()))
    );
}

#[tokio::test]
async fn api_invalid_session_resets() {
    // Arrange
    let transport =
        RecordingTransport::new(vec![ok_response(fixture("login_invalid_session.json"))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::InvalidSession(
            "XMO_INVALID_SESSION_ERR".to_owned()
        ))
    );
    assert_eq!(client.session.id(), 0);
    assert_eq!(client.session.nonce(), "");
    assert_eq!(client.session.request_id(), -1);
}

#[tokio::test]
async fn api_request_retry_error_maps() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(fixture("login_retry_error.json"))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::LoginRetry("XMO_LOGIN_RETRY_ERR".to_owned()))
    );
}

#[tokio::test]
async fn api_tolerant_of_non_utf8_reply() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(non_utf8_login_reply())]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(client.session.id(), 7);
    assert_eq!(client.session.nonce(), "ab\u{fffd}cd");
}

#[test]
fn lossy_utf8_decode() {
    // Arrange — an invalid UTF-8 byte inside one JSON string value.
    let mut body = br#"{"reply":{"error":{"description":"XMO_REQUEST_NO_ERR"},"actions":[{"callbacks":[{"parameters":{"value":"UP"#.to_vec();
    body.push(0xFF);
    body.extend_from_slice(br#""}}]}]}}"#);

    // Act
    let decoded = decode_reply(&body);

    // Assert
    let value = decoded.expect("a lossy body still parses as JSON");
    assert!(value.to_string().contains('\u{fffd}'));
    assert_eq!(
        value
            .pointer("/reply/actions/0/callbacks/0/parameters/value")
            .and_then(Value::as_str),
        Some("UP\u{fffd}")
    );
}

#[tokio::test]
async fn api_request_id_increments() {
    // Arrange
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("xpath_value.json")),
        ok_response(fixture("xpath_value.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222]),
    );

    // Act
    client
        .get_value_by_xpath("Device/DeviceInfo/SerialNumber")
        .await
        .expect("first read succeeds");
    client
        .get_value_by_xpath("Device/DeviceInfo/SerialNumber")
        .await
        .expect("second read succeeds");

    // Assert
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 2);
    let first = request_body(requests.first().expect("first request"));
    let second = request_body(requests.get(1).expect("second request"));
    assert_eq!(first.get("id").and_then(Value::as_i64), Some(0));
    assert_eq!(second.get("id").and_then(Value::as_i64), Some(1));
    assert_eq!(first.get("cnonce").and_then(Value::as_u64), Some(111));
    assert_eq!(second.get("cnonce").and_then(Value::as_u64), Some(222));
}

#[test]
fn client_config_debug_redacts_password() {
    // Arrange
    let config = config();

    // Act
    let rendered = format!("{config:?}");

    // Assert
    assert!(!rendered.contains(CREDENTIAL));
    assert!(rendered.contains("<redacted>"));
    assert!(rendered.contains("Legacy"));
}

#[tokio::test]
async fn api_invalid_json_reply_is_protocol() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(b"not json".to_vec())]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[tokio::test]
async fn api_missing_error_description_is_protocol() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(
        json!({"reply": {"error": {}}}).to_string().into_bytes(),
    )]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Protocol(
            "reply.error.description is missing".to_owned()
        ))
    );
}

#[tokio::test]
async fn api_missing_actions_is_protocol() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(
        json!({"reply": {"error": {"description": "XMO_REQUEST_ACTION_ERR"}}})
            .to_string()
            .into_bytes(),
    )]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Protocol("reply.actions is missing".to_owned()))
    );
}

#[tokio::test]
async fn api_missing_action_error_is_protocol() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_ACTION_ERR",
        vec![json!({})],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Protocol(
            "action.error.description is missing".to_owned()
        ))
    );
}

#[tokio::test]
async fn api_ok_description_is_success() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "Ok",
        vec![no_err_action(json!({"value": "UP"}))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert
    assert_eq!(result, Ok(json!("UP")));
}

#[tokio::test]
async fn api_unknown_request_description_is_not_an_error() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_SOMETHING_ELSE",
        vec![no_err_action(json!({"value": "UP"}))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert
    assert_eq!(result, Ok(json!("UP")));
}

#[tokio::test]
async fn api_scan_skips_no_err_actions() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_ACTION_ERR",
        vec![
            no_err_action(json!({"id": 1, "nonce": "n"})),
            error_action("XMO_AUTHENTICATION_ERR"),
        ],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Authentication(
            "XMO_AUTHENTICATION_ERR".to_owned()
        ))
    );
}

#[tokio::test]
async fn api_all_no_err_actions_is_success() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_ACTION_ERR",
        vec![no_err_action(json!({"value": "UP"}))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert
    assert_eq!(result, Ok(json!("UP")));
}

#[tokio::test]
async fn api_request_level_authentication_maps() {
    // Arrange
    let transport =
        RecordingTransport::new(vec![ok_response(reply("XMO_AUTHENTICATION_ERR", vec![]))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Authentication(
            "XMO_AUTHENTICATION_ERR".to_owned()
        ))
    );
}

#[tokio::test]
async fn api_request_level_access_restriction_maps() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_ACCESS_RESTRICTION_ERR",
        vec![],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::AccessRestriction(
            "XMO_ACCESS_RESTRICTION_ERR".to_owned()
        ))
    );
}

#[tokio::test]
async fn api_request_level_max_session_maps() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_MAX_SESSION_COUNT_ERR",
        vec![],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Err(ApiError::MaximumSessionCount));
}

#[tokio::test]
async fn api_request_level_login_retry_maps() {
    // Arrange
    let transport =
        RecordingTransport::new(vec![ok_response(reply("XMO_LOGIN_RETRY_ERR", vec![]))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::LoginRetry("XMO_LOGIN_RETRY_ERR".to_owned()))
    );
}

#[tokio::test(start_paused = true)]
async fn api_connection_error_maps() {
    // Arrange: `Full` retries a connector failure, so the queue holds one
    // failure per attempt.
    let transport =
        RecordingTransport::new(vec![Err(TransportError::Connect("refused".to_owned())); 5]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Err(ApiError::Connection("refused".to_owned())));
}

#[tokio::test(start_paused = true)]
async fn same_envelope_resent() {
    // Arrange: `get_value_by_xpath` uses `Full`, so two connector failures
    // make three attempts that must carry the same envelope bytes.
    let transport = RecordingTransport::new(vec![
        Err(TransportError::Connect("refused".to_owned())),
        Err(TransportError::Connect("refused".to_owned())),
        ok_response(reply(
            "XMO_REQUEST_NO_ERR",
            vec![no_err_action(json!({"value": "UP"}))],
        )),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_value_by_xpath("Device/WiFi/Status").await;

    // Assert
    assert_eq!(result, Ok(json!("UP")));
    let requests = recorder.requests();
    assert_eq!(requests.len(), 3);
    let first = requests
        .first()
        .and_then(req_body)
        .expect("the first attempt records a req field");
    assert!(
        requests
            .iter()
            .all(|request| req_body(request) == Some(first)),
        "every attempt must resend the same envelope bytes"
    );
}

#[tokio::test]
async fn login_timeout_map() {
    // Arrange
    let transport = RecordingTransport::new(vec![Err(TransportError::Timeout)]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Err(ApiError::LoginTimeout));
}

#[tokio::test]
async fn api_login_missing_id_is_unauthorized() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"nonce": "abc"}))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Unauthorized(
            "login reply has no session id".to_owned()
        ))
    );
}

#[tokio::test]
async fn api_login_missing_nonce_is_unauthorized() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"id": 1}))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Unauthorized(
            "login reply has no nonce".to_owned()
        ))
    );
}

#[tokio::test]
async fn api_login_id_out_of_range_is_unauthorized() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({
            "id": 2_147_483_648_i64,
            "nonce": "abc",
        }))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Unauthorized(
            "session id is out of range".to_owned()
        ))
    );
}

#[tokio::test]
async fn api_get_value_missing_value_is_null() {
    // Arrange — a present callback without `parameters.value` reads as null,
    // matching the oracle's `KeyError`-to-`None` conversion (`client.py:217-224`).
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({}))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert
    assert_eq!(result, Ok(Value::Null));
}

#[tokio::test]
async fn api_logout_does_not_reset_on_failure() {
    // Arrange
    let transport = RecordingTransport::new(vec![status_response(400, "bad request body")]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    client.session.store_login(12_345, "abcdef1234567890");
    let _ = client.session.next_request_id(false);

    // Act
    let result = client.logout().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::BadRequest("bad request body".to_owned()))
    );
    assert_eq!(client.session.id(), 12_345);
    assert_eq!(client.session.nonce(), "abcdef1234567890");
    assert_eq!(client.session.request_id(), 1);
}

#[test]
fn client_endpoint_accepts_http_scheme() {
    // Act
    let url = endpoint("http://192.168.1.1:8080");

    // Assert
    assert_eq!(url, "http://192.168.1.1:8080/cgi/json-req");
}

#[test]
fn client_endpoint_accepts_https_scheme() {
    // Act
    let url = endpoint("https://192.168.1.1:8443");

    // Assert
    assert_eq!(url, "https://192.168.1.1:8443/cgi/json-req");
}

#[test]
fn client_endpoint_defaults_to_http() {
    // Act
    let url = endpoint("192.168.1.1");

    // Assert
    assert_eq!(url, "http://192.168.1.1/cgi/json-req");
}

#[test]
fn rand_nonce_source_stays_below_upper_limit() {
    // Arrange
    let mut source = RandNonceSource;
    let upper = nonce_upper(false);

    // Act
    let nonce = source.next(upper);

    // Assert
    assert!(nonce < upper);
}

async fn sent_login(config: ClientConfig) -> Value {
    let transport = RecordingTransport::new(vec![ok_response(fixture("login_success.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config, SequenceNonceSource::new(vec![NONCE]));
    client.login().await.expect("login succeeds");
    let requests = sent_requests(&recorder);
    requests.into_iter().next().expect("one request")
}

#[tokio::test]
async fn api_login_priority_true() {
    // Arrange
    let config = config();

    // Act
    let request = sent_login(config).await;

    // Assert
    assert_eq!(
        request_body(&request)
            .get("priority")
            .and_then(Value::as_bool),
        Some(true)
    );
}

#[tokio::test]
async fn saltrouter_login_priority_false() {
    // Arrange
    let config = saltrouter_config();

    // Act
    let request = sent_login(config).await;

    // Assert
    assert_eq!(
        request_body(&request)
            .get("priority")
            .and_then(Value::as_bool),
        Some(false)
    );
}

#[tokio::test]
async fn api_login_persistent_bool() {
    // Act
    let request = sent_login(config()).await;

    // Assert
    assert_eq!(
        request_body(&request).pointer("/actions/0/parameters/persistent"),
        Some(&json!(true))
    );
}

#[tokio::test]
async fn saltrouter_login_persistent_string() {
    // Act
    let request = sent_login(saltrouter_config()).await;

    // Assert
    assert_eq!(
        request_body(&request).pointer("/actions/0/parameters/persistent"),
        Some(&json!("true"))
    );
}

#[tokio::test]
async fn cnonce_range_api() {
    // Arrange — the API range is exclusive at 500000.
    assert_eq!(nonce_upper(false), 500_000);
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("xpath_value.json")),
        ok_response(fixture("xpath_value.json")),
    ]);
    let recorder = transport.recorder();
    let (nonce, uppers) = BoundaryNonceSource::new(vec![0, 499_999]);
    let mut client = Client::new(transport, config(), nonce);

    // Act — both range boundaries are accepted.
    client
        .get_value_by_xpath("Device/Status")
        .await
        .expect("lower boundary read succeeds");
    client
        .get_value_by_xpath("Device/Status")
        .await
        .expect("upper boundary read succeeds");

    // Assert
    let requests = sent_requests(&recorder);
    let nonces = requests
        .iter()
        .map(|request| request_body(request).get("cnonce").and_then(Value::as_u64))
        .collect::<Vec<_>>();
    assert_eq!(nonces, vec![Some(0), Some(499_999)]);
    let upper_bounds = uppers.lock().expect("upper recorder lock").clone();
    assert_eq!(upper_bounds, vec![500_000, 500_000]);
}

#[tokio::test]
async fn cnonce_range_saltrouter() {
    // Arrange — the saltrouter range is exclusive at 4294967296.
    assert_eq!(nonce_upper(true), 4_294_967_296);
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("xpath_value.json")),
        ok_response(fixture("xpath_value.json")),
    ]);
    let recorder = transport.recorder();
    let (nonce, uppers) = BoundaryNonceSource::new(vec![0, 4_294_967_295]);
    let mut client = Client::new(transport, saltrouter_config(), nonce);

    // Act — both range boundaries are accepted.
    client
        .get_value_by_xpath("Device/Status")
        .await
        .expect("lower boundary read succeeds");
    client
        .get_value_by_xpath("Device/Status")
        .await
        .expect("upper boundary read succeeds");

    // Assert
    let requests = sent_requests(&recorder);
    let nonces = requests
        .iter()
        .map(|request| request_body(request).get("cnonce").and_then(Value::as_u64))
        .collect::<Vec<_>>();
    assert_eq!(nonces, vec![Some(0), Some(4_294_967_295)]);
    let upper_bounds = uppers.lock().expect("upper recorder lock").clone();
    assert_eq!(upper_bounds, vec![4_294_967_296, 4_294_967_296]);
}

/// Record each backoff delay without waiting.
#[derive(Debug, Default)]
struct RecordingClock {
    delays: Mutex<Vec<Duration>>,
}

impl RecordingClock {
    fn delays(&self) -> Vec<Duration> {
        self.delays.lock().expect("recording clock lock").clone()
    }
}

impl Clock for RecordingClock {
    fn sleep(&self, delay: Duration) -> BoxFuture<'_, ()> {
        self.delays
            .lock()
            .expect("recording clock lock")
            .push(delay);
        Box::pin(async {})
    }
}

#[test]
fn relogin_is_not_a_retry_trigger() {
    // Arrange — the four oracle exceptions re-login; every other error does not.
    let triggers = [
        ApiError::Authentication("XMO_AUTHENTICATION_ERR".to_owned()),
        ApiError::LoginRetry("XMO_LOGIN_RETRY_ERR".to_owned()),
        ApiError::LoginTimeout,
        ApiError::InvalidSession("XMO_INVALID_SESSION_ERR".to_owned()),
    ];
    let non_triggers = [
        ApiError::Connection("connection reset by peer".to_owned()),
        ApiError::Timeout,
        ApiError::Tls("bad trust anchor".to_owned()),
        ApiError::UnknownPath("XMO_UNKNOWN_PATH_ERR".to_owned()),
        ApiError::Unauthorized("no session".to_owned()),
    ];

    // Act and Assert
    assert!(triggers.iter().all(ApiError::is_relogin_trigger));
    assert!(non_triggers.iter().all(|error| !error.is_relogin_trigger()));
}

#[tokio::test]
async fn session_relogin_unit() {
    // Arrange — invalid session first, then a successful login, then the value.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(fixture("xpath_value.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );

    // Act
    let result = client
        .get_value_by_xpath("Device/WiFi/Radios/Radio[@uid='1']/Status")
        .await;

    // Assert
    assert_eq!(result, Ok(json!("UP")));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let login = request_body(requests.get(1).expect("the second request is the login"));
    assert_eq!(login.get("id").and_then(Value::as_i64), Some(0));
    assert_eq!(login.get("session-id").and_then(Value::as_i64), Some(0));
    assert_eq!(
        login.pointer("/actions/0/method").and_then(Value::as_str),
        Some("logIn")
    );
    let retried = request_body(
        requests
            .get(2)
            .expect("the third request is the retried read"),
    );
    assert_eq!(
        retried.get("session-id").and_then(Value::as_i64),
        Some(12_345)
    );
}

#[tokio::test]
async fn relogin_second_failure_propagates() {
    // Arrange — invalid session, successful login, invalid session again.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(fixture("login_invalid_session.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::InvalidSession(
            "XMO_INVALID_SESSION_ERR".to_owned()
        ))
    );
    assert_eq!(recorder.requests().len(), 3);
}

#[tokio::test]
async fn relogin_not_triggered_on_success() {
    // Arrange
    let transport = RecordingTransport::new(vec![ok_response(fixture("xpath_value.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert
    assert_eq!(result, Ok(json!("UP")));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let request = request_body(requests.first().expect("one request"));
    assert_eq!(
        request.pointer("/actions/0/method").and_then(Value::as_str),
        Some("getValue")
    );
}

#[tokio::test(start_paused = true)]
async fn reboot_shaped_transport_error_is_sent_once() {
    // Arrange — a failure after send (`Io`) is never a re-login trigger.
    let transport = RecordingTransport::new(vec![Err(TransportError::Io("dropped".to_owned())); 5]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert — the read uses `Full`, so the transport resends; none of those
    // attempts may become a `logIn`.
    assert_eq!(result, Err(ApiError::Connection("dropped".to_owned())));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 5);
    assert!(
        requests.iter().all(|request| request_body(request)
            .pointer("/actions/0/method")
            .and_then(Value::as_str)
            == Some("getValue")),
        "an I/O failure must never send a logIn"
    );

    // A `ConnectorOnly` policy does not resend after an `Io` failure.
    let clock = RecordingClock::default();
    let attempts = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&attempts);
    let outcome = retry::run(RetryPolicy::ConnectorOnly, &clock, || {
        counted.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Err::<(), TransportError>(TransportError::Io("dropped".to_owned())) })
    })
    .await;
    assert_eq!(outcome, Err(TransportError::Io("dropped".to_owned())));
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(clock.delays(), Vec::<Duration>::new());
}

#[tokio::test]
async fn api_reboot_action() {
    // Arrange — the modem accepts the reboot and returns no value.
    let transport =
        RecordingTransport::new(vec![ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new()))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.reboot().await;

    // Assert — the oracle action shape carries no `options` key.
    assert_eq!(result, Ok(Value::Null));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    let request = request_body(requests.first().expect("one request"));
    assert_eq!(
        request.pointer("/actions/0"),
        Some(&json!({
            "id": 0,
            "method": "reboot",
            "xpath": "Device",
            "parameters": {"source": "GUI"},
        }))
    );
}

#[tokio::test(start_paused = true)]
async fn api_reboot_connector_only() {
    // Arrange — two connector failures before the wire, then an accepted
    // reboot. A connector failure is safe to retry.
    let transport = RecordingTransport::new(vec![
        Err(TransportError::Connect("refused".to_owned())),
        Err(TransportError::Connect("refused".to_owned())),
        ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new())),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.reboot().await;

    // Assert
    assert_eq!(result, Ok(Value::Null));
    assert_eq!(recorder.requests().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn api_reboot_post_send_io_not_resent() {
    // Arrange — a failure after send has an unknown outcome, so the request
    // must never be resent.
    let transport = RecordingTransport::new(vec![Err(TransportError::Io("dropped".to_owned())); 5]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.reboot().await;

    // Assert — one request and the error surfaced.
    assert_eq!(result, Err(ApiError::Connection("dropped".to_owned())));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_reboot_rest() {
    // Arrange — a REST 204 maps to null.
    let transport = RecordingTransport::new(vec![response(204, &[], b"")]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.reboot().await;

    // Assert — no legacy POST; the call posts the REST reboot path with no form
    // field.
    assert_eq!(result, Ok(Value::Null));
    let requests = recorder.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests.first().map(|request| (
            request.method.clone(),
            request.url.clone(),
            request.form.clone()
        )),
        Some((
            reqwest::Method::POST,
            "http://192.168.1.1/api/v1/device/reboot".to_owned(),
            Vec::new()
        ))
    );
}

#[tokio::test]
async fn api_reboot_rest_json() {
    // Arrange — a JSON REST 200 maps to its value.
    let transport = RecordingTransport::new(vec![json_response(r#"{"accepted":true}"#)]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.reboot().await;

    // Assert
    assert_eq!(result, Ok(json!({"accepted": true})));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_reboot_rest_text() {
    // Arrange — a non-JSON REST 200 maps to its text.
    let transport = RecordingTransport::new(vec![response(200, &[], b"rebooting")]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.reboot().await;

    // Assert
    assert_eq!(result, Ok(json!("rebooting")));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn api_reboot_rest_post_send_io_not_resent() {
    // Arrange — a failure after send must not be resent (RD-4).
    let transport = RecordingTransport::new(vec![Err(TransportError::Io("dropped".to_owned())); 5]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.reboot().await;

    // Assert
    assert_eq!(result, Err(ApiError::Connection("dropped".to_owned())));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn relogin_failure_propagates() {
    // Arrange — the read returns an invalid session, then the re-login fails
    // with an authentication error; no second read may follow.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_auth_error.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222]),
    );

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Authentication(
            "XMO_AUTHENTICATION_ERR".to_owned()
        ))
    );
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests
            .get(1)
            .and_then(|request| request_body(request).pointer("/actions/0/method"))
            .and_then(Value::as_str),
        Some("logIn")
    );
}

#[test]
fn rand_nonce_zero_upper_is_zero() {
    // Arrange — an empty range is widened to `0..1` by the `.max(1)` branch.
    let mut source = RandNonceSource;

    // Act and Assert
    assert_eq!(source.next(0), 0);
    assert_eq!(source.next(1), 0);
}

#[expect(
    clippy::too_many_lines,
    reason = "the probe's two request digests are asserted in one sequence"
)]
#[tokio::test]
async fn api_encryption_probe_order() {
    // Arrange — MD5 is rejected, MD5_NONCE succeeds, and each attempt draws
    // its own cnonce.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_auth_error.json")),
        ok_response(fixture("login_success.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222]),
    );

    // Act
    let result = client.detect_encryption_method().await;

    // Assert — the probe stops at the second method after exactly two requests.
    assert_eq!(result, Ok(Some(EncryptionMethod::Md5Nonce)));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 2);
    // The first attempt signs with the MD5 digest over its own id and cnonce.
    let first = request_body(requests.first().expect("the first probe request"));
    let first_id = first
        .get("id")
        .and_then(Value::as_i64)
        .expect("request id is an integer");
    let first_cnonce = first
        .get("cnonce")
        .and_then(Value::as_u64)
        .expect("cnonce is an integer");
    assert_eq!(first_cnonce, 111);
    let expected_first = auth_key(
        EncryptionMethod::Md5,
        USER,
        CREDENTIAL,
        "",
        first_id,
        first_cnonce,
    );
    assert_eq!(
        first.get("auth-key").and_then(Value::as_str),
        Some(expected_first.as_str())
    );
    let body = request_body(requests.get(1).expect("the second probe request"));
    let request_id = body
        .get("id")
        .and_then(Value::as_i64)
        .expect("request id is an integer");
    let cnonce = body
        .get("cnonce")
        .and_then(Value::as_u64)
        .expect("cnonce is an integer");
    assert_eq!(cnonce, 222);
    // The failed MD5 attempt never stored a server nonce, so the MD5_NONCE
    // formula signs with the empty nonce it ignores anyway.
    let expected = auth_key(
        EncryptionMethod::Md5Nonce,
        USER,
        CREDENTIAL,
        "",
        request_id,
        cnonce,
    );
    assert_eq!(
        body.get("auth-key").and_then(Value::as_str),
        Some(expected.as_str())
    );
}

#[tokio::test]
async fn api_encryption_probe_third_call_is_sha512() {
    // Arrange — MD5 and MD5_NONCE are rejected, so SHA512 is the third attempt.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_auth_error.json")),
        ok_response(fixture("login_auth_error.json")),
        ok_response(fixture("login_success.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );

    // Act
    let result = client.detect_encryption_method().await;

    // Assert — the third request is signed with the SHA512 digest.
    assert_eq!(result, Ok(Some(EncryptionMethod::Sha512)));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let body = request_body(requests.get(2).expect("the third probe request"));
    let request_id = body
        .get("id")
        .and_then(Value::as_i64)
        .expect("request id is an integer");
    let cnonce = body
        .get("cnonce")
        .and_then(Value::as_u64)
        .expect("cnonce is an integer");
    assert_eq!(cnonce, 333);
    // Neither rejected attempt stored a server nonce, so SHA512 signs the
    // pre-login empty nonce.
    let expected = auth_key(
        EncryptionMethod::Sha512,
        USER,
        CREDENTIAL,
        "",
        request_id,
        cnonce,
    );
    assert_eq!(
        body.get("auth-key").and_then(Value::as_str),
        Some(expected.as_str())
    );
}

#[tokio::test]
async fn api_encryption_probe_auto_after_rest_fallback_still_probes() {
    // Arrange — the AUTO client already fell back to REST, but the probe still
    // tries the legacy API first (`client.py:610-613`).
    let transport = RecordingTransport::new(vec![ok_response(fixture("login_success.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );
    client.session.set_mode(ApiMode::Rest);

    // Act
    let result = client.detect_encryption_method().await;

    // Assert — configured REST no longer short-circuits the probe to NONE.
    assert_eq!(result, Ok(Some(EncryptionMethod::Md5)));
    let requests = recorder.requests();
    assert_eq!(requests.len(), 1);
    let request = requests.first().expect("one legacy probe request");
    assert_eq!(request.url, "http://192.168.1.1/cgi/json-req");
    assert_eq!(
        decoded_request(request)
            .pointer("/request/actions/0/method")
            .and_then(Value::as_str),
        Some("logIn")
    );
    assert_eq!(client.active_api_mode(), ApiMode::Legacy);
}

#[tokio::test]
async fn api_encryption_failed_probe_leaves_session_untouched() {
    // Arrange — a seeded session and three rejected methods.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_auth_error.json")),
        ok_response(fixture("login_auth_error.json")),
        ok_response(fixture("login_auth_error.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );
    client.session.store_login(12_345, SERVER_NONCE);
    let seeded_request_id = client.session.next_request_id(false);

    // Act
    let result = client.detect_encryption_method().await;

    // Assert — no method matched and the probe restored the caller's session.
    assert_eq!(result, Ok(None));
    assert_eq!(client.session.id(), 12_345);
    assert_eq!(client.session.nonce(), SERVER_NONCE);
    assert_eq!(client.session.request_id(), seeded_request_id);
    assert_eq!(recorder.requests().len(), 3);
}

#[tokio::test]
async fn rest_200_non_json_content_type_is_text() {
    // Arrange — the body is valid JSON but the content type is not JSON.
    let transport = RecordingTransport::new(vec![response(
        200,
        &[("content-type", "text/plain")],
        br#"{"ok":true}"#,
    )]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client
        .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
        .await;

    // Assert — the oracle's `response.json()` rejects this content type.
    assert_eq!(result, Ok(RestBody::Text(r#"{"ok":true}"#.to_owned())));
}

#[tokio::test]
async fn rest_200_empty_json_content_type_is_text() {
    // Arrange — a JSON content type over an empty body cannot decode.
    let transport = RecordingTransport::new(vec![response(
        200,
        &[("content-type", "application/json")],
        b"",
    )]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client
        .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
        .await;

    // Assert — the oracle's JSONDecodeError falls back to `response.text()`.
    assert_eq!(result, Ok(RestBody::Text(String::new())));
}

#[tokio::test]
async fn rest_200_suffix_json_content_type_is_json() {
    // Arrange — a structured-syntax content type names JSON, so the body
    // decodes rather than returning as text.
    let transport = RecordingTransport::new(vec![response(
        200,
        &[("content-type", "application/vnd.x+json")],
        br#"{"ok":true}"#,
    )]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client
        .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
        .await;

    // Assert
    assert_eq!(result, Ok(RestBody::Json(json!({"ok": true}))));
}

#[tokio::test]
async fn api_encryption_lockout_stops() {
    // Arrange — a login lockout must stop the probe immediately.
    let transport = RecordingTransport::new(vec![ok_response(fixture("login_retry_error.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.detect_encryption_method().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::LoginRetry("XMO_LOGIN_RETRY_ERR".to_owned()))
    );
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_encryption_probe_resets_session() {
    // Arrange — the second method succeeds and leaves a logged-in session.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_auth_error.json")),
        ok_response(fixture("login_success.json")),
    ]);
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222]),
    );

    // Act
    let result = client.detect_encryption_method().await;

    // Assert — the probe clears the login it used to detect the method.
    assert_eq!(result, Ok(Some(EncryptionMethod::Md5Nonce)));
    assert_eq!(client.session.id(), 0);
    assert_eq!(client.session.nonce(), "");
    assert_eq!(client.session.request_id(), -1);
}

#[tokio::test]
async fn api_encryption_probe_rest_returns_none() {
    // Arrange — a client configured for REST always uses the NONE passthrough.
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.detect_encryption_method().await;

    // Assert — detection makes no request in REST mode.
    assert_eq!(result, Ok(Some(EncryptionMethod::None)));
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn api_encryption_probe_no_match_returns_none() {
    // Arrange — every legacy method is rejected.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_auth_error.json")),
        ok_response(fixture("login_auth_error.json")),
        ok_response(fixture("login_auth_error.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );

    // Act
    let result = client.detect_encryption_method().await;

    // Assert — three methods probed, no method matched.
    assert_eq!(result, Ok(None));
    assert_eq!(recorder.requests().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn api_encryption_probe_timeout_continues() {
    // Arrange — a login timeout means "try the next method", not "stop".
    let transport = RecordingTransport::new(vec![
        Err(TransportError::Timeout),
        ok_response(fixture("login_success.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222]),
    );

    // Act
    let result = client.detect_encryption_method().await;

    // Assert
    assert_eq!(result, Ok(Some(EncryptionMethod::Md5Nonce)));
    assert_eq!(recorder.requests().len(), 2);
}

fn request_header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find_map(|(key, value)| key.eq_ignore_ascii_case(name).then_some(value.as_str()))
}

#[tokio::test]
async fn rest_login_posts_form_and_absorbs_cookie() {
    // Arrange — the login reply sets a session cookie on an IP literal; the
    // next REST request must replay it.
    let transport = RecordingTransport::new(vec![
        response(200, &[("set-cookie", "sess=abc; Path=/; HttpOnly")], b"{}"),
        response(
            200,
            &[("content-type", "application/json")],
            br#"{"ok":true}"#,
        ),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.login().await;
    let read = client
        .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
        .await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(read, Ok(RestBody::Json(json!({"ok": true}))));
    assert_eq!(client.active_api_mode(), ApiMode::Rest);
    assert_eq!(client.session.cookies().get("sess"), Some("abc"));
    let requests = recorder.requests();
    assert_eq!(requests.len(), 2);
    let login = requests.first().expect("one login request");
    assert_eq!(login.method, reqwest::Method::POST);
    assert_eq!(login.url, "http://192.168.1.1/api/v1/login");
    assert_eq!(
        login.form,
        vec![
            ("login".to_owned(), USER.to_owned()),
            ("password".to_owned(), CREDENTIAL.to_owned()),
        ]
    );
    let device = requests.get(1).expect("one device request");
    assert_eq!(request_header(device, "cookie"), Some("sess=abc"));
    assert_eq!(device.url, "http://192.168.1.1/api/v1/device");
}

#[tokio::test]
async fn rest_login_401_is_authentication() {
    // Arrange
    let transport = RecordingTransport::new(vec![response(401, &[], b"bad credentials")]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Authentication("bad credentials".to_owned()))
    );
}

#[tokio::test]
async fn rest_logout_posts_underscore_and_clears() {
    // Arrange
    let transport = RecordingTransport::new(vec![response(204, &[], b"")]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );
    client.session.absorb_cookies(&["sess=abc"]);

    // Act
    let result = client.logout().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert!(client.session.cookies().is_empty());
    assert_eq!(client.session.id(), -1);
    let requests = recorder.requests();
    let logout = requests.first().expect("one logout request");
    assert_eq!(logout.method, reqwest::Method::POST);
    assert_eq!(logout.url, "http://192.168.1.1/api/v1/logout");
    assert_eq!(logout.form, vec![("_".to_owned(), String::new())]);
}

#[tokio::test]
async fn rest_204_is_empty() {
    // Arrange
    let transport = RecordingTransport::new(vec![response(204, &[], b"")]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client
        .rest_request(reqwest::Method::POST, "/api/v1/device/reboot", Vec::new())
        .await;

    // Assert
    assert_eq!(result, Ok(RestBody::Empty));
}

#[tokio::test]
async fn rest_non_json_200_is_text() {
    // Arrange
    let transport = RecordingTransport::new(vec![response(200, &[], b"<html>ok</html>")]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client
        .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
        .await;

    // Assert
    assert_eq!(result, Ok(RestBody::Text("<html>ok</html>".to_owned())));
}

#[tokio::test]
async fn rest_status_errors_carry_body() {
    // Arrange — one reply per mapped status.
    let transport = RecordingTransport::new(vec![
        response(401, &[], b"no session"),
        response(403, &[], b"forbidden"),
        response(404, &[], b"missing endpoint"),
        response(400, &[], b"bad form"),
    ]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act and Assert
    assert_eq!(
        client
            .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
            .await,
        Err(ApiError::Unauthorized("no session".to_owned()))
    );
    assert_eq!(
        client
            .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
            .await,
        Err(ApiError::Unauthorized("forbidden".to_owned()))
    );
    assert_eq!(
        client
            .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
            .await,
        Err(ApiError::UnsupportedHost("missing endpoint".to_owned()))
    );
    assert_eq!(
        client
            .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
            .await,
        Err(ApiError::BadRequest("bad form".to_owned()))
    );
}

#[tokio::test]
async fn legacy_ignores_set_cookie() {
    // Arrange — a legacy reply that carries a cookie header must not store it.
    let transport = RecordingTransport::new(vec![response(
        200,
        &[("set-cookie", "sess=abc; Path=/")],
        &fixture("login_success.json"),
    )]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(client.active_api_mode(), ApiMode::Legacy);
    assert!(client.session.cookies().is_empty());
}

#[tokio::test]
async fn rest_mode_rejects_legacy_read() {
    // Arrange — the REST mode comes from the config, before any request.
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert
    assert!(matches!(result, Err(ApiError::NotSupportedInRest(_))));
    assert_eq!(recorder.requests().len(), 0);
}

#[expect(
    clippy::too_many_lines,
    reason = "the six endpoint shapes are asserted in one table"
)]
#[tokio::test]
async fn rest_contract_endpoint_shapes() {
    // Arrange — one 204 reply per endpoint.
    let transport = RecordingTransport::new(vec![
        response(204, &[], b""),
        response(204, &[], b""),
        response(204, &[], b""),
        response(204, &[], b""),
        response(204, &[], b""),
        response(204, &[], b""),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    client.login().await.expect("rest login succeeds");
    client.logout().await.expect("rest logout succeeds");
    client
        .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
        .await
        .expect("device read succeeds");
    client
        .rest_request(reqwest::Method::GET, "/api/v1/home", Vec::new())
        .await
        .expect("home read succeeds");
    client
        .rest_request(reqwest::Method::GET, "/api/v1/hosts", Vec::new())
        .await
        .expect("hosts read succeeds");
    client
        .rest_request(reqwest::Method::POST, "/api/v1/device/reboot", Vec::new())
        .await
        .expect("reboot succeeds");

    // Assert
    let shapes = recorder
        .requests()
        .iter()
        .map(|request| (request.method.clone(), request.url.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        shapes,
        vec![
            (
                reqwest::Method::POST,
                "http://192.168.1.1/api/v1/login".to_owned()
            ),
            (
                reqwest::Method::POST,
                "http://192.168.1.1/api/v1/logout".to_owned()
            ),
            (
                reqwest::Method::GET,
                "http://192.168.1.1/api/v1/device".to_owned()
            ),
            (
                reqwest::Method::GET,
                "http://192.168.1.1/api/v1/home".to_owned()
            ),
            (
                reqwest::Method::GET,
                "http://192.168.1.1/api/v1/hosts".to_owned()
            ),
            (
                reqwest::Method::POST,
                "http://192.168.1.1/api/v1/device/reboot".to_owned()
            ),
        ]
    );
}

fn count_rest_logins(recorder: &Recorder) -> usize {
    recorder
        .requests()
        .iter()
        .filter(|request| request.url.ends_with("/api/v1/login"))
        .count()
}

#[tokio::test]
async fn auto_legacy_success() {
    // Arrange — the configured AUTO mode starts on the legacy API.
    let transport = RecordingTransport::new(vec![ok_response(fixture("login_success.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );
    assert_eq!(client.active_api_mode(), ApiMode::Legacy);

    // Act
    let result = client.login().await;

    // Assert — a successful legacy login never tries REST.
    assert_eq!(result, Ok(()));
    assert_eq!(client.active_api_mode(), ApiMode::Legacy);
    assert_eq!(client.session.id(), 12_345);
    assert_eq!(recorder.requests().len(), 1);
    assert_eq!(count_rest_logins(&recorder), 0);
}

#[tokio::test]
async fn auto_fallback_on_unsupported_host() {
    // Arrange — the legacy endpoint is missing, so the host is REST-only.
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        ok_response(b"{}".to_vec()),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(client.active_api_mode(), ApiMode::Rest);
    assert_eq!(count_rest_logins(&recorder), 1);
    let requests = recorder.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests.first().map(|request| request.url.as_str()),
        Some("http://192.168.1.1/cgi/json-req")
    );
    assert_eq!(
        requests.get(1).map(|request| request.url.as_str()),
        Some("http://192.168.1.1/api/v1/login")
    );
}

#[tokio::test]
async fn auto_fallback_on_service_unavailable_text() {
    // Arrange — a 503 body with the trigger text in mixed case.
    let transport = RecordingTransport::new(vec![
        status_response(503, "Service Unavailable"),
        ok_response(b"{}".to_vec()),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(client.active_api_mode(), ApiMode::Rest);
    assert_eq!(count_rest_logins(&recorder), 1);
}

#[tokio::test]
async fn auto_fallback_on_html_text() {
    // Arrange — a 400 body that is an HTML error page.
    let transport = RecordingTransport::new(vec![
        status_response(400, "<html><body>bad request</body></html>"),
        ok_response(b"{}".to_vec()),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(client.active_api_mode(), ApiMode::Rest);
    assert_eq!(count_rest_logins(&recorder), 1);
}

#[tokio::test]
async fn auto_no_fallback_on_authentication() {
    // Arrange — a legacy reply that rejects the credentials.
    let transport = RecordingTransport::new(vec![ok_response(fixture("login_auth_error.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let result = client.login().await;

    // Assert — an authentication failure must never fall back to REST.
    assert_eq!(
        result,
        Err(ApiError::Authentication(
            "XMO_AUTHENTICATION_ERR".to_owned()
        ))
    );
    assert_eq!(client.active_api_mode(), ApiMode::Legacy);
    assert_eq!(recorder.requests().len(), 1);
    assert_eq!(count_rest_logins(&recorder), 0);
}

#[tokio::test]
async fn auto_rest_failure_restores_legacy_state() {
    // Arrange — legacy is missing and REST rejects the credentials.
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        status_response(401, "bad credentials"),
    ]);
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let result = client.login().await;

    // Assert — the REST authentication error wins and legacy is restored.
    assert_eq!(
        result,
        Err(ApiError::Authentication("bad credentials".to_owned()))
    );
    assert_eq!(client.active_api_mode(), ApiMode::Legacy);
}

#[tokio::test]
async fn auto_active_mode_is_observable() {
    // Arrange — a REST-only host.
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        ok_response(b"{}".to_vec()),
    ]);
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );
    assert_eq!(client.active_api_mode(), ApiMode::Legacy);

    // Act
    client.login().await.expect("fallback login succeeds");

    // Assert — the client exposes the mode that the fallback selected.
    assert_eq!(client.active_api_mode(), ApiMode::Rest);
}

#[tokio::test]
async fn api_encryption_probe_auto_detects_rest() {
    // Arrange — the legacy probe is missing, so REST login then logout follow.
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        ok_response(b"{}".to_vec()),
        response(204, &[], b""),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let result = client.detect_encryption_method().await;

    // Assert
    assert_eq!(result, Ok(Some(EncryptionMethod::None)));
    assert_eq!(client.active_api_mode(), ApiMode::Rest);
    let requests = recorder.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(
        requests.get(1).map(|request| request.url.as_str()),
        Some("http://192.168.1.1/api/v1/login")
    );
    assert_eq!(
        requests.get(2).map(|request| request.url.as_str()),
        Some("http://192.168.1.1/api/v1/logout")
    );
}

#[tokio::test]
async fn api_encryption_probe_auto_propagates_non_fallback_error() {
    // Arrange — a legacy 500 whose body carries no fallback trigger.
    let transport = RecordingTransport::new(vec![status_response(500, "internal failure")]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let result = client.detect_encryption_method().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Unknown("internal failure".to_owned()))
    );
    assert_eq!(recorder.requests().len(), 1);
    assert_eq!(count_rest_logins(&recorder), 0);
}

#[tokio::test]
async fn auto_rest_failure_returns_legacy_error() {
    // Arrange — legacy is missing and the REST login fails with a server error.
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        status_response(500, "rest internal failure"),
    ]);
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let result = client.login().await;

    // Assert — the original legacy error wins and legacy is restored.
    assert_eq!(
        result,
        Err(ApiError::UnsupportedHost("missing endpoint".to_owned()))
    );
    assert_eq!(client.active_api_mode(), ApiMode::Legacy);
}

#[tokio::test]
async fn rest_login_non_401_failure_propagates() {
    // Arrange — a REST 400 must not become an authentication error.
    let transport = RecordingTransport::new(vec![status_response(400, "bad form")]);
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.login().await;

    // Assert
    assert_eq!(result, Err(ApiError::BadRequest("bad form".to_owned())));
}

#[tokio::test(start_paused = true)]
async fn rest_request_transport_error_maps() {
    // Arrange — the `Full` policy retries a connect failure and an I/O failure
    // five times each before it returns the last attempt's failure.
    let mut responses = Vec::new();
    responses.resize_with(5, || Err(TransportError::Connect("refused".to_owned())));
    responses.resize_with(10, || Err(TransportError::Io("reset".to_owned())));
    let transport = RecordingTransport::new(responses);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let connect = client
        .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
        .await;
    let io = client
        .rest_request(reqwest::Method::GET, "/api/v1/device", Vec::new())
        .await;

    // Assert
    assert_eq!(connect, Err(ApiError::Connection("refused".to_owned())));
    assert_eq!(io, Err(ApiError::Connection("reset".to_owned())));
    assert_eq!(recorder.requests().len(), 10);
}

#[tokio::test]
async fn probe_logout_failure_is_suppressed() {
    // Arrange — the AUTO probe falls back to REST, then the REST logout fails.
    let transport = RecordingTransport::new(vec![
        status_response(404, "missing endpoint"),
        ok_response(b"{}".to_vec()),
        status_response(500, "logout failed"),
    ]);
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let result = client.detect_encryption_method().await;

    // Assert — a failed best-effort logout cannot fail a successful detection.
    assert_eq!(result, Ok(Some(EncryptionMethod::None)));
}

#[tokio::test]
async fn auto_text_matrix_unknown_html_and_badrequest_service_unavailable() {
    // Arrange — `Unknown` carrying HTML, then `BadRequest` carrying the text.
    let html_transport = RecordingTransport::new(vec![
        status_response(500, "<html><body>failure</body></html>"),
        ok_response(b"{}".to_vec()),
    ]);
    let mut html_client = Client::new(
        html_transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let html_result = html_client.login().await;

    // Assert
    assert_eq!(html_result, Ok(()));
    assert_eq!(html_client.active_api_mode(), ApiMode::Rest);

    // Arrange
    let text_transport = RecordingTransport::new(vec![
        status_response(400, "Service Unavailable"),
        ok_response(b"{}".to_vec()),
    ]);
    let mut text_client = Client::new(
        text_transport,
        auto_config(),
        SequenceNonceSource::new(vec![NONCE]),
    );

    // Act
    let text_result = text_client.login().await;

    // Assert
    assert_eq!(text_result, Ok(()));
    assert_eq!(text_client.active_api_mode(), ApiMode::Rest);
}

#[test]
fn client_debug_redacts_password() {
    // Arrange
    let client = Client::new(
        RecordingTransport::new(Vec::new()),
        config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let rendered = format!("{client:?}");

    // Assert
    assert!(!rendered.contains(CREDENTIAL));
    assert!(rendered.contains("Client"));
    assert!(rendered.contains("Session"));
}

#[tokio::test]
async fn auto_relogin_fallback_blocks_legacy_read() {
    // Arrange — the read fails with an invalid session; the AUTO re-login then
    // falls back to REST; the retried read must not go to a REST router's
    // legacy endpoint.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        status_response(404, "missing endpoint"),
        ok_response(b"{}".to_vec()),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        auto_config(),
        SequenceNonceSource::new(vec![111, 222]),
    );

    // Act
    let result = client.get_value_by_xpath("Device/Status").await;

    // Assert — only the failed read, its legacy re-login and the REST login
    // are sent; the retried read never reaches the wire.
    assert!(matches!(result, Err(ApiError::NotSupportedInRest(_))));
    assert_eq!(client.active_api_mode(), ApiMode::Rest);
    let urls = recorder
        .requests()
        .iter()
        .map(|request| request.url.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        urls,
        vec![
            "http://192.168.1.1/cgi/json-req".to_owned(),
            "http://192.168.1.1/cgi/json-req".to_owned(),
            "http://192.168.1.1/api/v1/login".to_owned(),
        ]
    );
    assert_eq!(count_rest_logins(&recorder), 1);
}

#[tokio::test]
async fn api_speedtest_action() {
    // Arrange — the modem accepts an unblocked speed test and returns the bare
    // reply.
    let expected: Value = serde_json::from_slice(&reply("XMO_REQUEST_NO_ERR", Vec::new()))
        .expect("the reply fixture is JSON");
    let transport =
        RecordingTransport::new(vec![ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new()))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.run_speed_test(false).await;

    // Assert — the raw reply returns unchanged, and the action carries the
    // exact `speedTestClient` shape with no `options` key.
    assert_eq!(result, Ok(expected));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    assert_eq!(
        request_body(requests.first().expect("one request"))
            .pointer("/actions/0")
            .cloned(),
        Some(json!({
            "id": 0,
            "method": "speedTestClient",
            "xpath": "Device/IP/Diagnostics/SpeedTest",
            "parameters": {"BlockTraffic": false},
        }))
    );
}

#[tokio::test]
async fn api_speedtest_action_block_traffic() {
    // Arrange — the modem accepts the blocking speed test and returns the bare
    // reply.
    let expected: Value = serde_json::from_slice(&reply("XMO_REQUEST_NO_ERR", Vec::new()))
        .expect("the reply fixture is JSON");
    let transport =
        RecordingTransport::new(vec![ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new()))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.run_speed_test(true).await;

    // Assert — the blocking flag reaches the action.
    assert_eq!(result, Ok(expected));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    assert_eq!(
        request_body(requests.first().expect("one request"))
            .pointer("/actions/0")
            .cloned(),
        Some(json!({
            "id": 0,
            "method": "speedTestClient",
            "xpath": "Device/IP/Diagnostics/SpeedTest",
            "parameters": {"BlockTraffic": true},
        }))
    );
}

#[tokio::test]
async fn api_speedtest_rest_is_not_supported() {
    // Arrange — REST mode refuses the legacy-only action before any request.
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.run_speed_test(false).await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::NotSupportedInRest(
            "run_speed_test is not available with REST API mode".to_owned()
        ))
    );
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn api_speedtest_results_rest_is_not_supported() {
    // Arrange — REST mode refuses the legacy-only read before any request.
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_speed_test_results().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::NotSupportedInRest(
            "get_speed_test_results is not available with REST API mode".to_owned()
        ))
    );
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn api_speedtest_connector_only() {
    // Arrange — two connector failures before the wire, then an accepted
    // speed test. A connector failure is safe to retry.
    let expected: Value = serde_json::from_slice(&reply("XMO_REQUEST_NO_ERR", Vec::new()))
        .expect("the reply fixture is JSON");
    let transport = RecordingTransport::new(vec![
        Err(TransportError::Connect("refused".to_owned())),
        Err(TransportError::Connect("refused".to_owned())),
        ok_response(reply("XMO_REQUEST_NO_ERR", Vec::new())),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.run_speed_test(true).await;

    // Assert
    assert_eq!(result, Ok(expected));
    assert_eq!(recorder.requests().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn api_speedtest_post_send_io_not_resent() {
    // Arrange — a failure after send has an unknown outcome, so the request
    // must never be resent.
    let transport = RecordingTransport::new(vec![Err(TransportError::Io("dropped".to_owned())); 5]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.run_speed_test(false).await;

    // Assert — one request and the error surfaced.
    assert_eq!(result, Err(ApiError::Connection("dropped".to_owned())));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_speedtest_results_synthetic() {
    // Arrange — the committed bare history object wrapped in the oracle reply
    // shape. The value walker decamelizes `SpeedTest`/`History` to
    // `speed_test`/`history` before the parser sees it.
    let history: Value = serde_json::from_slice(&fixture("speed_test_results_synthetic.json"))
        .expect("fixture is JSON");
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(
            json!({"value": {"SpeedTest": {"History": history}}}),
        )],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_speed_test_results().await;

    // Assert — two rows, rendered at UTC per RD-3.
    assert_eq!(
        result,
        Ok(vec![
            SpeedTestResult {
                timestamp: "2023-11-14 22:13:20".to_owned(),
                selected_server_address: "a".to_owned(),
                block_traffic: false,
                latency: "10".to_owned(),
                upload: 1.5,
                download: 10.5,
            },
            SpeedTestResult {
                timestamp: "2023-11-14 22:15:00".to_owned(),
                selected_server_address: "b".to_owned(),
                block_traffic: true,
                latency: "20".to_owned(),
                upload: 2.5,
                download: 20.5,
            },
        ])
    );
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    assert_eq!(
        request_body(requests.first().expect("one request"))
            .pointer("/actions/0/xpath")
            .and_then(Value::as_str),
        Some("Device/IP/Diagnostics/SpeedTest")
    );
}

#[tokio::test]
async fn api_speedtest_empty_history() {
    // Arrange — an empty-object history carries no rows.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(
            json!({"value": {"SpeedTest": {"History": {}}}}),
        )],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_speed_test_results().await;

    // Assert
    assert_eq!(result, Ok(Vec::new()));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_speedtest_null_history() {
    // Arrange — a null history carries no rows.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(
            json!({"value": {"SpeedTest": {"History": null}}}),
        )],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_speed_test_results().await;

    // Assert
    assert_eq!(result, Ok(Vec::new()));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_speedtest_missing_history() {
    // Arrange — the reply has no `speed_test`. The oracle raises an uncaught
    // `KeyError`; the target returns a typed protocol error.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"value": {}}))],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_speed_test_results().await;

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_speedtest_missing_history_key() {
    // Arrange — the reply has `speed_test` but no `history`. The oracle raises
    // an uncaught `KeyError`; the target returns a typed protocol error.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"value": {"SpeedTest": {}}}))],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_speed_test_results().await;

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_logs_uri_shape() {
    // Arrange — the download-URI reply, then the raw log body.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("logs_shape.json")),
        status_response(200, "<redacted-log-line>"),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert — the second GET body returns unchanged.
    assert_eq!(result, Ok("<redacted-log-line>".to_owned()));
    let requests = recorder.requests();
    assert_eq!(requests.len(), 2);

    let action_request = requests.first().expect("one action request");
    assert_eq!(action_request.method, reqwest::Method::POST);
    assert_eq!(action_request.url, "http://192.168.1.1/cgi/json-req");
    assert_eq!(
        decoded_request(action_request).pointer("/request/actions/0"),
        Some(&json!({
            "id": 0,
            "method": "getVendorLogDownloadURI",
            "xpath": "Device/DeviceInfo/VendorLogFiles/VendorLogFile%5B%40uid%3D%271%27%5D",
        }))
    );

    let get_request = requests.get(1).expect("one GET request");
    assert_eq!(get_request.method, reqwest::Method::GET);
    assert_eq!(get_request.url, "http://192.168.1.1/logs/vendor.log");
    assert_eq!(get_request.headers, Vec::new());
    assert_eq!(get_request.form, Vec::new());
}

#[test]
fn api_logs_fixture_is_redacted() {
    // Arrange
    let text = String::from_utf8(fixture("logs_shape.json")).expect("fixture is UTF-8");
    let value: Value = serde_json::from_str(&text).expect("fixture is JSON");

    // Act
    let log_text = value
        .get("log_text")
        .and_then(Value::as_str)
        .expect("fixture carries log_text");
    let lower = text.to_lowercase();

    // Assert — the URI is the shape the client extracts, and every log line is
    // a redacted placeholder with no credential-like token in the file.
    assert_eq!(
        value
            .pointer("/reply/actions/0/callbacks/0/parameters/uri")
            .and_then(Value::as_str),
        Some("/logs/vendor.log")
    );
    assert!(log_text.lines().all(|line| line.contains("<redacted-")));
    assert!(!lower.contains("password"));
    assert!(!lower.contains("passwd"));
    assert!(!lower.contains("secret"));
    assert!(!lower.contains("auth-key"));
    assert!(!lower.contains("credential"));
    assert!(!lower.contains("token"));
    assert!(!lower.contains("admin"));
}

#[tokio::test]
async fn api_logs_second_get_non_200_returns_text() {
    // Arrange — a 500 second response is surfaced, not swallowed.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("logs_shape.json")),
        status_response(500, "<redacted-error-line>"),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert
    assert_eq!(result, Ok("<redacted-error-line>".to_owned()));
    assert_eq!(recorder.requests().len(), 2);
}

#[tokio::test]
async fn api_logs_second_get_transport_failure() {
    // Arrange — a transport failure on the second GET maps through
    // `from_transport`.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("logs_shape.json")),
        Err(TransportError::Io("dropped".to_owned())),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert
    assert_eq!(result, Err(ApiError::Connection("dropped".to_owned())));
    assert_eq!(recorder.requests().len(), 2);
}

#[tokio::test]
async fn api_logs_second_get_invalid_utf8_is_lossy() {
    // Arrange — the log body carries one byte that is not UTF-8.
    let mut body = b"<redacted-".to_vec();
    body.push(0xFF);
    body.extend_from_slice(b">");
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("logs_shape.json")),
        response(200, &[], &body),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert — the invalid byte is replaced instead of failing the call.
    assert_eq!(result, Ok("<redacted-\u{FFFD}>".to_owned()));
    assert_eq!(recorder.requests().len(), 2);
}

#[tokio::test]
async fn api_logs_relogin_retries_once() {
    // Arrange — an invalid session, a successful login, the retried action,
    // then the raw GET.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(fixture("logs_shape.json")),
        status_response(200, "<redacted-log-line>"),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321, 987_654]),
    );

    // Act
    let result = client.get_logs().await;

    // Assert — four requests: the action, the login, the retried action, the GET.
    assert_eq!(result, Ok("<redacted-log-line>".to_owned()));
    let requests = recorder.requests();
    assert_eq!(requests.len(), 4);
    let first = decoded_request(requests.first().expect("first request"));
    let login = decoded_request(requests.get(1).expect("login request"));
    let retried = decoded_request(requests.get(2).expect("retried request"));
    assert_eq!(
        first
            .pointer("/request/actions/0/method")
            .and_then(Value::as_str),
        Some("getVendorLogDownloadURI")
    );
    assert_eq!(
        login
            .pointer("/request/actions/0/method")
            .and_then(Value::as_str),
        Some("logIn")
    );
    assert_eq!(
        retried
            .pointer("/request/actions/0/method")
            .and_then(Value::as_str),
        Some("getVendorLogDownloadURI")
    );
    let get_request = requests.get(3).expect("GET request");
    assert_eq!(get_request.method, reqwest::Method::GET);
    assert_eq!(get_request.url, "http://192.168.1.1/logs/vendor.log");
    assert_eq!(get_request.form, Vec::new());
}

#[tokio::test]
async fn api_logs_relogin_failure_propagates() {
    // Arrange — the action returns an invalid session, then the re-login fails
    // with an authentication error; no retried action or GET may follow.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_auth_error.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321]),
    );

    // Act
    let result = client.get_logs().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Authentication(
            "XMO_AUTHENTICATION_ERR".to_owned()
        ))
    );
    assert_eq!(recorder.requests().len(), 2);
}

#[tokio::test]
async fn api_logs_relogin_missing_uri_returns_protocol() {
    // Arrange — an invalid session, then a successful login, then a retried
    // action whose callback carries no `parameters.uri`.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(reply(
            "XMO_REQUEST_NO_ERR",
            vec![no_err_action(json!({"value": "missing"}))],
        )),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![NONCE, 654_321, 987_654]),
    );

    // Act
    let result = client.get_logs().await;

    // Assert — the retried action's missing URI propagates, and no GET follows.
    assert!(matches!(result, Err(ApiError::Protocol(_))));
    assert_eq!(recorder.requests().len(), 3);
}

#[tokio::test]
async fn api_logs_missing_uri() {
    // Arrange — the action succeeds but the callback carries no `parameters.uri`.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"value": "missing"}))],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert — a typed protocol error, and no GET is attempted.
    assert!(matches!(result, Err(ApiError::Protocol(_))));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_logs_non_trigger_error_propagates() {
    // Arrange — the first logs action fails with a 400, which is not a re-login
    // trigger, so no `logIn` follows.
    let transport = RecordingTransport::new(vec![status_response(400, "bad request")]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert — the error propagates, the only request is the action, and no
    // second GET happens.
    assert_eq!(result, Err(ApiError::BadRequest("bad request".to_owned())));
    let requests = recorder.requests();
    assert_eq!(requests.len(), 1);
    let action_request = requests.first().expect("one action request");
    assert_eq!(action_request.method, reqwest::Method::POST);
    assert_eq!(
        decoded_request(action_request)
            .pointer("/request/actions/0/method")
            .and_then(Value::as_str),
        Some("getVendorLogDownloadURI")
    );
}

#[tokio::test]
async fn api_logs_rejects_non_origin_relative_uri() {
    // Arrange — the device supplies a URI without a leading slash, which would
    // rewrite the userinfo of the origin URL.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"uri": "@evil.example/x"}))],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert — a protocol error, and no second request.
    assert!(matches!(result, Err(ApiError::Protocol(_))));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_logs_rejects_protocol_relative_uri() {
    // Arrange — the device supplies a protocol-relative URI.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"uri": "//evil.example/x"}))],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert — a protocol error, and no second request.
    assert!(matches!(result, Err(ApiError::Protocol(_))));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_logs_rejects_absolute_uri() {
    // Arrange — the device supplies an absolute URI with its own scheme.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"uri": "http://evil/x"}))],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert — a protocol error, and no second request.
    assert!(matches!(result, Err(ApiError::Protocol(_))));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_logs_rejects_embedded_scheme_uri() {
    // Arrange — the device supplies an origin-relative-looking path that still
    // embeds a scheme marker.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"uri": "/logs://evil/x"}))],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_logs().await;

    // Assert — a protocol error, and no second request.
    assert!(matches!(result, Err(ApiError::Protocol(_))));
    assert_eq!(recorder.requests().len(), 1);
}

#[tokio::test]
async fn api_logs_rest_is_not_supported() {
    // Arrange — the oracle posts the legacy action even in REST mode; the
    // target refuses the call instead (typed divergence).
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_logs().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::NotSupportedInRest(
            "get_logs is not available with REST API mode".to_owned()
        ))
    );
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn api_wan_status_fixture() {
    // Arrange — the committed live `IP_DATA` read wrapped as a legacy reply
    // (`docs/captures/live-read-20261206T160458.txt:34`, redacted).
    let transport = RecordingTransport::new(vec![ok_response(fixture("wan_ip_data.json"))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_wan_status().await;

    // Assert — the read walks the reply and returns the projected model.
    let wan = result.expect("the live IP_DATA fixture parses");
    assert_eq!(wan.status, "UP");
    assert_eq!(wan.ifname.as_deref(), Some("ppp0"));
    assert_eq!(wan.last_change_secs, Some(88_255));
    assert_eq!(wan.ipv4.len(), 1);
    assert_eq!(wan.ipv6.len(), 3);
    assert_eq!(wan.ipv6_prefixes.len(), 4);
    assert_eq!(wan.stats.bytes_sent, Some(json!("21749412855")));
    assert_eq!(wan.stats.bytes_received, Some(json!("23318811268")));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    assert_eq!(
        request_body(requests.first().expect("one request"))
            .pointer("/actions/0/xpath")
            .and_then(Value::as_str),
        Some(r#"Device/IP/Interfaces/Interface[Alias="IP_DATA"]"#)
    );
}

#[tokio::test]
async fn api_wan_status_unknown_leaf_is_none() {
    // Arrange — the minimum reply: only `Status` plus an unmapped
    // `UnknownLeaf`. Every optional leaf stays absent, the arrays are empty,
    // and `stats` defaults with no invented values (`DESIGN.md` §5.2).
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(
            json!({"value": {"Interface": {"Status": "UP", "UnknownLeaf": 1}}}),
        )],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_wan_status().await;

    // Assert — the projection ignores `UnknownLeaf`: the model still parses
    // and every known field is unaffected.
    let wan = result.expect("the minimal reply parses");
    assert_eq!(wan.status, "UP");
    assert_eq!(wan.ifname, None);
    assert_eq!(wan.last_change_secs, None);
    assert_eq!(wan.ipv4.len(), 0);
    assert_eq!(wan.ipv6.len(), 0);
    assert_eq!(wan.ipv6_prefixes.len(), 0);
    assert_eq!(wan.stats.bytes_sent, None);
    assert_eq!(wan.stats.bytes_received, None);
    assert_eq!(wan.stats.errors_sent, None);
    assert_eq!(wan.stats.errors_received, None);
    assert_eq!(wan.stats.discard_packets_sent, None);
    assert_eq!(wan.stats.discard_packets_received, None);
    // `WanStatus` has no field for `UnknownLeaf`, so it never reaches the
    // projected output; the known leaves above stay exactly as supplied.
    let projected = serde_json::to_value(&wan).expect("the projection serializes");
    assert!(projected.get("UnknownLeaf").is_none());
    assert_eq!(projected.get("status").and_then(Value::as_str), Some("UP"));
}

#[tokio::test]
async fn api_wan_status_missing_interface() {
    // Arrange — the walked value carries no `interface` key.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"value": {"Other": 1}}))],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_wan_status().await;

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[tokio::test]
async fn api_wan_status_non_object_interface_is_protocol() {
    // Arrange — the walked `interface` key is not an object.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(
            json!({"value": {"Interface": "not-an-object"}}),
        )],
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_wan_status().await;

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[tokio::test]
async fn api_wan_status_read_error_propagates() {
    // Arrange — the underlying read reports an unknown path, which is not a
    // re-login trigger, so it propagates unchanged.
    let transport =
        RecordingTransport::new(vec![ok_response(fixture("xpath_unknown_path_error.json"))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));

    // Act
    let result = client.get_wan_status().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::UnknownPath("XMO_UNKNOWN_PATH_ERR".to_owned()))
    );
}

#[tokio::test]
async fn api_wan_status_rest_is_not_supported() {
    // Arrange — no REST oracle or hardware exists, so the target refuses the
    // legacy-only read instead of sending it (typed divergence).
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client.get_wan_status().await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::NotSupportedInRest(
            "get_wan_status is not available with REST API mode".to_owned()
        ))
    );
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn request_partial_results() {
    // Arrange — a fresh session logs in first, then the mixed batch reply keeps
    // one action error and leaves its neighbours successful
    // (`saltrouter_cli/client.py:245-283`).
    let partial = json!({
        "reply": {
            "error": {"description": "XMO_REQUEST_ACTION_ERR"},
            "actions": [
                no_err_action(json!({"value": {"Status": "UP"}})),
                json!({
                    "error": {"code": 16_777_248_i64, "description": "XMO_INVALID_PATH_ERR"}
                }),
                no_err_action(json!({})),
            ],
        }
    })
    .to_string()
    .into_bytes();
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_success.json")),
        ok_response(partial),
    ]);
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222]),
    );

    // Act
    let result = client
        .execute_actions(vec![
            Action::get_value("Device/Status"),
            Action::set_value("Device/Name", json!("Home")),
            Action::delete_child("Device/Child[@uid='1']"),
        ])
        .await;

    // Assert
    let outcomes = result.expect("the mixed batch returns one outcome per action");
    assert_eq!(outcomes.len(), 3);
    let first = outcomes.first().expect("position 0");
    let second = outcomes.get(1).expect("position 1");
    let third = outcomes.get(2).expect("position 2");
    assert_eq!((first.ok, second.ok, third.ok), (true, false, true));
    assert_eq!(
        second
            .error
            .as_ref()
            .and_then(|error| error.description.as_deref()),
        Some("XMO_INVALID_PATH_ERR")
    );
    assert_eq!(first.xpath.as_deref(), Some("Device/Status"));
    assert_eq!(third.xpath.as_deref(), Some("Device/Child[@uid='1']"));
}

#[tokio::test]
async fn request_level_error_aborts_batch() {
    // Arrange — the session is already logged in, so the batch is the only
    // request; a request-level error aborts it with no outcomes.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_ACCESS_RESTRICTION_ERR",
        Vec::new(),
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![
            Action::get_value("Device/Status"),
            Action::get_value("Device/Name"),
        ])
        .await;

    // Assert — the oracle raises XmoError for a non-auth request failure
    // (`saltrouter_cli/client.py:261-264`); the xpath comes from the batch.
    assert_eq!(
        result,
        Err(ApiError::Router(RouterError {
            description: "XMO_ACCESS_RESTRICTION_ERR".to_owned(),
            code: None,
            xpath: Some("Device/Status".to_owned()),
        }))
    );
    assert_eq!(sent_requests(&recorder).len(), 1);
}

#[tokio::test]
async fn request_level_unknown_path_is_router_with_code() {
    // Arrange — a request-level error carries its numeric code.
    let body = json!({
        "reply": {
            "error": {"code": 16_777_248_i64, "description": "XMO_UNKNOWN_PATH_ERR"},
            "actions": [],
        }
    })
    .to_string()
    .into_bytes();
    let transport = RecordingTransport::new(vec![ok_response(body)]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![Action::get_value("Device/Nope")])
        .await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Router(RouterError {
            description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
            code: Some(16_777_248),
            xpath: Some("Device/Nope".to_owned()),
        }))
    );
}

#[tokio::test]
async fn request_level_error_without_xpath_is_router() {
    // Arrange — an RPC action carries no xpath.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_ACCESS_RESTRICTION_ERR",
        Vec::new(),
    ))]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![Action::rpc(None, "reboot", None)])
        .await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Router(RouterError {
            description: "XMO_ACCESS_RESTRICTION_ERR".to_owned(),
            code: None,
            xpath: None,
        }))
    );
}

#[tokio::test]
async fn request_session_relogin() {
    // Arrange — a logged-in session receives an invalid-session reply that
    // carries only the description, so the client clears the session, logs in
    // again with `session-id: 0`, and resends once
    // (`saltrouter_cli/client.py:255-260`).
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(reply(
            "XMO_REQUEST_NO_ERR",
            vec![no_err_action(json!({"value": {"Status": "UP"}}))],
        )),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![Action::get_value("Device/Status")])
        .await;

    // Assert
    let outcomes = result.expect("the re-login retry succeeds");
    assert_eq!(outcomes.first().map(|outcome| outcome.ok), Some(true));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let relogin = request_body(requests.get(1).expect("the second request is the re-login"));
    assert_eq!(relogin.get("session-id").and_then(Value::as_i64), Some(0));
    assert_eq!(
        relogin.pointer("/actions/0/method").and_then(Value::as_str),
        Some("logIn")
    );
}

#[tokio::test]
async fn request_timeout_error_relogins() {
    // Arrange — the session error arrives as the numeric timeout code with an
    // arbitrary description, which the numeric match takes first
    // (`saltrouter_cli/client.py:43-48`).
    let timeout = json!({
        "reply": {
            "error": {"code": 16_777_220_i64, "description": "session timed out"},
            "actions": [],
        }
    })
    .to_string()
    .into_bytes();
    let transport = RecordingTransport::new(vec![
        ok_response(timeout),
        ok_response(fixture("login_success.json")),
        ok_response(reply(
            "XMO_REQUEST_NO_ERR",
            vec![no_err_action(json!({"value": {"Status": "UP"}}))],
        )),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![Action::get_value("Device/Status")])
        .await;

    // Assert
    let outcomes = result.expect("the timeout re-login retry succeeds");
    assert_eq!(outcomes.first().map(|outcome| outcome.ok), Some(true));
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let relogin = request_body(requests.get(1).expect("the second request is the re-login"));
    assert_eq!(relogin.get("session-id").and_then(Value::as_i64), Some(0));
}

#[tokio::test]
async fn request_auth_error_clears_session() {
    // Arrange — a logged-in session gets a request-level authentication error,
    // which clears the session (`saltrouter_cli/client.py:261-264`).
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_AUTHENTICATION_ERR",
        Vec::new(),
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![Action::get_value("Device/Status")])
        .await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Authentication(
            "XMO_AUTHENTICATION_ERR".to_owned()
        ))
    );
    assert_eq!(sent_requests(&recorder).len(), 1);
    assert_eq!(client.session.id(), 0);
}

#[tokio::test]
async fn action_batch_no_retry() {
    // Arrange — a connect failure on a logged-in session.
    let connect_transport =
        RecordingTransport::new(vec![Err(TransportError::Connect("refused".to_owned()))]);
    let connect_recorder = connect_transport.recorder();
    let mut connect_client = Client::new(
        connect_transport,
        config(),
        SequenceNonceSource::new(vec![111]),
    );
    connect_client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let connect_result = connect_client
        .execute_actions(vec![Action::get_value("Device/Status")])
        .await;

    // Assert — the batch is never retried.
    assert_eq!(
        connect_result,
        Err(ApiError::Connection("refused".to_owned()))
    );
    assert_eq!(sent_requests(&connect_recorder).len(), 1);

    // Arrange — an I/O failure in a separate client.
    let io_transport = RecordingTransport::new(vec![Err(TransportError::Io("dropped".to_owned()))]);
    let io_recorder = io_transport.recorder();
    let mut io_client = Client::new(io_transport, config(), SequenceNonceSource::new(vec![111]));
    io_client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let io_result = io_client
        .execute_actions(vec![Action::get_value("Device/Status")])
        .await;

    // Assert — one send under each failure kind.
    assert_eq!(io_result, Err(ApiError::Connection("dropped".to_owned())));
    assert_eq!(sent_requests(&io_recorder).len(), 1);
}

#[tokio::test]
async fn request_empty_sends_nothing() {
    // Arrange — no response is queued, so any send would panic.
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(Vec::new()));

    // Act
    let result = client.execute_actions(Vec::new()).await;

    // Assert
    assert_eq!(result, Ok(Vec::new()));
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn request_rest_is_not_supported() {
    // Arrange — no response is queued, so any send would panic.
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );

    // Act
    let result = client
        .execute_actions(vec![Action::get_value("Device/Status")])
        .await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::NotSupportedInRest(
            "execute_actions is not available with REST API mode".to_owned()
        ))
    );
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn request_second_session_error_is_err() {
    // Arrange — invalid session, a successful re-login, then a second invalid
    // session, which must be returned without a third send.
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_invalid_session.json")),
        ok_response(fixture("login_success.json")),
        ok_response(fixture("login_invalid_session.json")),
    ]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222, 333]),
    );
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![Action::get_value("Device/Status")])
        .await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::InvalidSession(
            "XMO_INVALID_SESSION_ERR".to_owned()
        ))
    );
    assert_eq!(client.session.id(), 0);
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 3);
    let relogin = request_body(requests.get(1).expect("the second request is the re-login"));
    assert_eq!(relogin.get("session-id").and_then(Value::as_i64), Some(0));
}

#[tokio::test]
async fn request_missing_actions_is_protocol() {
    // Arrange — a logged-in session gets a request-action error with no
    // `reply.actions` array, so the outcome mapping cannot start.
    let body = json!({
        "reply": {"error": {"description": "XMO_REQUEST_ACTION_ERR"}}
    })
    .to_string()
    .into_bytes();
    let transport = RecordingTransport::new(vec![ok_response(body)]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![Action::get_value("Device/Status")])
        .await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Protocol("reply.actions is missing".to_owned()))
    );
    assert_eq!(sent_requests(&recorder).len(), 1);
}

#[tokio::test]
async fn request_short_reply_is_protocol() {
    // Arrange — three actions sent but only two replied, so the positional
    // mapping must refuse instead of truncating to two outcomes.
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "XMO_REQUEST_NO_ERR",
        vec![
            no_err_action(json!({"value": 1})),
            no_err_action(json!({"value": 2})),
        ],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![
            Action::get_value("Device/A"),
            Action::get_value("Device/B"),
            Action::get_value("Device/C"),
        ])
        .await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::Protocol(
            "reply.actions length does not match the sent batch".to_owned()
        ))
    );
    assert_eq!(sent_requests(&recorder).len(), 1);
}

#[tokio::test]
async fn request_ok_description_batch() {
    // Arrange — a firmware that describes a batch reply `"Ok"` while the
    // actions stay positional (`client.py:267`).
    let transport = RecordingTransport::new(vec![ok_response(reply(
        "Ok",
        vec![no_err_action(json!({"value": {"Status": "UP"}}))],
    ))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client
        .execute_actions(vec![Action::get_value("Device/Status")])
        .await;

    // Assert — the reply maps its one positional outcome.
    let outcomes = result.expect("an Ok batch returns its positional outcomes");
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes.first().map(|outcome| outcome.ok), Some(true));
    assert_eq!(sent_requests(&recorder).len(), 1);
}

fn action_count(request: &Value) -> Option<usize> {
    request_body(request)
        .get("actions")
        .and_then(Value::as_array)
        .map(Vec::len)
}

fn coded_error_action(description: &str) -> Value {
    json!({"error": {"code": 16_777_248_i64, "description": description}})
}

#[tokio::test]
async fn get_many_chunks() {
    // Arrange — 91 keys need one request of 90 and one of 1
    // (`saltrouter_cli/client.py:305-314`).
    let xpaths = (0..91)
        .map(|index| (format!("key{index}"), format!("Device/Leaf{index}")))
        .collect::<Vec<_>>();
    let first_reply = reply(
        "XMO_REQUEST_NO_ERR",
        (0..90)
            .map(|index| no_err_action(json!({"value": index})))
            .collect(),
    );
    let second_reply = reply(
        "XMO_REQUEST_NO_ERR",
        vec![no_err_action(json!({"value": 90}))],
    );
    let transport =
        RecordingTransport::new(vec![ok_response(first_reply), ok_response(second_reply)]);
    let recorder = transport.recorder();
    let mut client = Client::new(
        transport,
        config(),
        SequenceNonceSource::new(vec![111, 222]),
    );
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let values = client
        .get_many(&xpaths, false)
        .await
        .expect("both chunks read");

    // Assert
    assert_eq!(values.len(), 91);
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 2);
    assert_eq!(
        action_count(requests.first().expect("the first chunk")),
        Some(90)
    );
    assert_eq!(
        action_count(requests.get(1).expect("the second chunk")),
        Some(1)
    );
}

#[tokio::test]
async fn get_many_records_failure_as_none() {
    // Arrange — the middle action fails, so its key reads as `None` while its
    // neighbours keep their values (`saltrouter_cli/client.py:305-314`).
    let xpaths = vec![
        ("first".to_owned(), "Device/First".to_owned()),
        ("second".to_owned(), "Device/Second".to_owned()),
        ("third".to_owned(), "Device/Third".to_owned()),
    ];
    let body = reply(
        "XMO_REQUEST_ACTION_ERR",
        vec![
            no_err_action(json!({"value": "one"})),
            coded_error_action("XMO_INVALID_PATH_ERR"),
            no_err_action(json!({"value": "three"})),
        ],
    );
    let transport = RecordingTransport::new(vec![ok_response(body)]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client.get_many(&xpaths, false).await;

    // Assert
    assert_eq!(
        result,
        Ok(vec![
            ("first".to_owned(), Some(json!("one"))),
            ("second".to_owned(), None),
            ("third".to_owned(), Some(json!("three"))),
        ])
    );
}

#[tokio::test]
async fn get_many_raise_on_error() {
    // Arrange — the same mixed reply with `raise_on_error` maps the first failed
    // action through `from_error_description` (`sr_client.py:311-314`).
    let xpaths = vec![
        ("first".to_owned(), "Device/First".to_owned()),
        ("second".to_owned(), "Device/Second".to_owned()),
        ("third".to_owned(), "Device/Third".to_owned()),
    ];
    let body = reply(
        "XMO_REQUEST_ACTION_ERR",
        vec![
            no_err_action(json!({"value": "one"})),
            coded_error_action("XMO_INVALID_PATH_ERR"),
            no_err_action(json!({"value": "three"})),
        ],
    );
    let transport = RecordingTransport::new(vec![ok_response(body)]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client.get_many(&xpaths, true).await;

    // Assert
    assert_eq!(
        result,
        Err(ApiError::UnknownPath("XMO_INVALID_PATH_ERR".to_owned()))
    );
    assert_eq!(sent_requests(&recorder).len(), 1);
}

#[tokio::test]
async fn get_many_preserves_order() {
    // Arrange — every action succeeds, so `raise_on_error` changes nothing and
    // the reply order follows the input order (`sr_client.py:305-314`).
    let xpaths = vec![
        ("zeta".to_owned(), "Device/Zeta".to_owned()),
        ("alpha".to_owned(), "Device/Alpha".to_owned()),
        ("mike".to_owned(), "Device/Mike".to_owned()),
    ];
    let body = reply(
        "XMO_REQUEST_NO_ERR",
        vec![
            no_err_action(json!({"value": "z"})),
            no_err_action(json!({"value": "a"})),
            no_err_action(json!({"value": "m"})),
        ],
    );
    let transport = RecordingTransport::new(vec![ok_response(body)]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client.get_many(&xpaths, true).await;

    // Assert
    assert_eq!(
        result,
        Ok(vec![
            ("zeta".to_owned(), Some(json!("z"))),
            ("alpha".to_owned(), Some(json!("a"))),
            ("mike".to_owned(), Some(json!("m"))),
        ])
    );
}

#[tokio::test]
async fn get_many_empty_sends_nothing() {
    // Arrange — no response is queued, so any send would fail.
    let xpaths: Vec<(String, String)> = Vec::new();
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(Vec::new()));

    // Act
    let result = client.get_many(&xpaths, false).await;

    // Assert
    assert_eq!(result, Ok(Vec::new()));
    assert_eq!(recorder.requests().len(), 0);
}

#[tokio::test]
async fn get_many_exactly_ninety() {
    // Arrange — exactly one full chunk needs one request with 90 actions
    // (`saltrouter_cli/client.py:306`).
    let xpaths = (0..90)
        .map(|index| (format!("key{index}"), format!("Device/Leaf{index}")))
        .collect::<Vec<_>>();
    let body = reply(
        "XMO_REQUEST_NO_ERR",
        (0..90)
            .map(|index| no_err_action(json!({"value": index})))
            .collect(),
    );
    let transport = RecordingTransport::new(vec![ok_response(body)]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let values = client
        .get_many(&xpaths, false)
        .await
        .expect("one full chunk reads");

    // Assert
    assert_eq!(values.len(), 90);
    let requests = sent_requests(&recorder);
    assert_eq!(requests.len(), 1);
    assert_eq!(
        action_count(requests.first().expect("the one chunk")),
        Some(90)
    );
}

#[tokio::test]
async fn get_many_missing_description_is_unknown() {
    // Arrange — the failed action carries a code but no description.
    let xpaths = vec![("first".to_owned(), "Device/First".to_owned())];
    let body = reply(
        "XMO_REQUEST_ACTION_ERR",
        vec![json!({"error": {"code": 16_777_242_i64}})],
    );
    let transport = RecordingTransport::new(vec![ok_response(body)]);
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![111]));
    client.session.store_login(12_345, SERVER_NONCE);

    // Act
    let result = client.get_many(&xpaths, true).await;

    // Assert — a missing description maps to the documented fallback.
    assert_eq!(
        result,
        Err(ApiError::Unknown(
            "action failed without a description".to_owned()
        ))
    );
}

/// Hold the raw-action contract suite (`PARITY.md` §4.5).
///
/// The suite pins four §4.5 rows on one recorded batch:
///
/// - `action` and `rpc`: the builder wire shapes.
/// - `request(actions)`: the positional outcome mapping.
/// - `getValue`: the multi-node unwrap and the capability passthrough.
/// - `_parse_action`: the callback-error precedence.
///
/// The per-row tests stay in their modules, so this suite adds no copy.
mod contract {
    use super::*;

    #[expect(
        clippy::too_many_lines,
        reason = "the composed suite asserts three outcome positions and three wire actions in one recorded batch"
    )]
    #[tokio::test]
    async fn raw_action_contract_suite() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Arrange — one request-action reply with one action object per sent
        // action: a two-node read with a capability, an arbitrary RPC and a
        // failed write whose callback repeats the action error.
        let batch_reply = json!({
            "reply": {
                "error": {"description": "XMO_REQUEST_ACTION_ERR"},
                "actions": [
                    {
                        "error": {"description": "XMO_NO_ERR"},
                        "callbacks": [
                            {
                                "parameters": {
                                    "value": {"A": 1},
                                    "capability": {"name": true},
                                },
                            },
                            {"parameters": {"value": {"B": 2}}},
                        ],
                    },
                    {
                        "error": {"description": "XMO_NO_ERR"},
                        "callbacks": [{"parameters": {"accepted": true}}],
                    },
                    {
                        "error": {
                            "code": 16_777_242_i64,
                            "description": "XMO_INVALID_PATH_ERR",
                        },
                        "callbacks": [{
                            "result": {
                                "code": 16_777_242_i64,
                                "description": "XMO_INVALID_PATH_ERR",
                            },
                        }],
                    },
                ],
            }
        })
        .to_string()
        .into_bytes();
        let transport = RecordingTransport::new(vec![ok_response(batch_reply)]);
        let recorder = transport.recorder();
        let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
        // Skip the auto-login, so the batch is the only request.
        client.session.store_login(12_345, SERVER_NONCE);

        // Act
        let outcomes = client
            .execute_actions(vec![
                Action::get_value("Device/Info/Name"),
                Action::rpc(
                    Some("Device"),
                    "customMethod",
                    Some(json!({"source": "GUI"})),
                ),
                Action::set_value("Device/Info/Name", json!(5)),
            ])
            .await?;

        // Assert — one positional outcome per sent action.
        assert_eq!(outcomes.len(), 3);
        let read = outcomes.first().ok_or("position 0")?;
        let rpc = outcomes.get(1).ok_or("position 1")?;
        let write = outcomes.get(2).ok_or("position 2")?;
        assert_eq!((read.ok, rpc.ok, write.ok), (true, true, false));

        // Assert — the read unwraps both nodes to a list and keeps the first
        // callback capability (`saltrouter_cli/client.py:291-296`).
        assert_eq!(read.value, Some(json!([1, 2])));
        assert_eq!(read.capability, Some(json!({"name": true})));

        // Assert — the RPC exposes its first callback parameters.
        assert_eq!(rpc.parameters, Some(json!({"accepted": true})));

        // Assert — the failed write keeps the callback error description
        // (`saltrouter_cli/client.py:274-287`).
        assert_eq!(
            write
                .error
                .as_ref()
                .and_then(|error| error.description.as_deref()),
            Some("XMO_INVALID_PATH_ERR")
        );

        // Assert — one request, whose wire actions are exactly the three
        // builders in input order, with ids assigned at send and the caller's
        // RPC parameters unchanged (`saltrouter_cli/client.py:88-96,203`).
        let requests = sent_requests(&recorder);
        assert_eq!(requests.len(), 1);
        let body = request_body(requests.first().ok_or("the batch request")?);
        let actions = body
            .get("actions")
            .and_then(Value::as_array)
            .ok_or("the request carries actions")?;
        let methods = actions
            .iter()
            .map(|action| action.get("method").and_then(Value::as_str))
            .collect::<Vec<_>>();
        let ids = actions
            .iter()
            .map(|action| action.get("id").and_then(Value::as_u64))
            .collect::<Vec<_>>();
        assert_eq!(
            methods,
            [Some("getValue"), Some("customMethod"), Some("setValue")]
        );
        assert_eq!(ids, [Some(0), Some(1), Some(2)]);
        assert_eq!(
            actions
                .get(1)
                .and_then(|action| action.get("parameters"))
                .cloned(),
            Some(json!({"source": "GUI"}))
        );
        Ok(())
    }
}

#[test]
fn client_session_state_roundtrip() {
    // Arrange
    let transport = RecordingTransport::new(Vec::new());
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(Vec::new()));
    let state = SessionState {
        session_id: 7,
        nonce: "server-nonce".to_owned(),
        request_id: 42,
    };

    // Act
    client.restore_session(state.clone());

    // Assert
    assert_eq!(client.session_state(), state);
}

#[test]
fn client_restore_session_sets_legacy_mode() {
    // Arrange
    let transport = RecordingTransport::new(Vec::new());
    let mut client = Client::new(
        transport,
        rest_config(),
        SequenceNonceSource::new(Vec::new()),
    );
    assert_eq!(client.active_api_mode(), ApiMode::Rest);
    let state = SessionState {
        session_id: 7,
        nonce: "server-nonce".to_owned(),
        request_id: 3,
    };

    // Act
    client.restore_session(state);

    // Assert
    assert_eq!(client.active_api_mode(), ApiMode::Legacy);
    assert!(client.is_logged_in());
}

#[test]
fn client_forget_session_clears_a_restored_session() {
    // Arrange
    let transport = RecordingTransport::new(Vec::new());
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(Vec::new()));
    client.restore_session(SessionState {
        session_id: 7,
        nonce: "server-nonce".to_owned(),
        request_id: 42,
    });
    assert!(client.is_logged_in());

    // Act
    client.forget_session();

    // Assert
    assert!(!client.is_logged_in());
    let state = client.session_state();
    assert_eq!(state.session_id, 0);
    assert_eq!(state.request_id, -1);
    assert_eq!(state.nonce, "");
}

#[tokio::test]
async fn client_logout_without_session_sends_nothing() {
    // Arrange
    let transport = RecordingTransport::new(Vec::new());
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(Vec::new()));

    // Act
    let result = client.logout().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(recorder.requests().len(), 0);
}

#[test]
fn client_base_url_formats_bare_host() {
    // Arrange
    let transport = RecordingTransport::new(Vec::new());
    let client = Client::new(transport, config(), SequenceNonceSource::new(Vec::new()));

    // Act
    let base_url = client.base_url();

    // Assert
    assert_eq!(base_url, "http://192.168.1.1");
}

#[test]
fn client_base_url_keeps_scheme() {
    // Arrange
    let transport = RecordingTransport::new(Vec::new());
    let settings = ClientConfig {
        host: "https://192.168.1.1:8443".to_owned(),
        ..config()
    };
    let client = Client::new(transport, settings, SequenceNonceSource::new(Vec::new()));

    // Act
    let base_url = client.base_url();

    // Assert
    assert_eq!(base_url, "https://192.168.1.1:8443");
}

#[test]
fn client_is_logged_in_tracks_session_id() {
    // Arrange
    let transport = RecordingTransport::new(Vec::new());
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(Vec::new()));
    assert!(!client.is_logged_in());
    client.restore_session(SessionState {
        session_id: 0,
        nonce: String::new(),
        request_id: -1,
    });
    assert!(!client.is_logged_in());

    // Act
    client.restore_session(SessionState {
        session_id: 5,
        nonce: "server-nonce".to_owned(),
        request_id: 0,
    });

    // Assert
    assert!(client.is_logged_in());

    // Act — the logout sentinel is -1, not a logged-in session.
    client.session.reset_after_logout();

    // Assert
    assert!(!client.is_logged_in());
}

#[tokio::test]
async fn client_logout_after_logout_sends_nothing() {
    // Arrange — one successful logout leaves the -1 sentinel in the session.
    let transport = RecordingTransport::new(vec![ok_response(reply("XMO_REQUEST_NO_ERR", vec![]))]);
    let recorder = transport.recorder();
    let mut client = Client::new(transport, config(), SequenceNonceSource::new(vec![NONCE]));
    client.session.store_login(12_345, SERVER_NONCE);
    client.logout().await.expect("the first logout succeeds");

    // Act
    let result = client.logout().await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(recorder.requests().len(), 1);
}

#[test]
fn router_error_is_not_an_unsupported_rest_endpoint() {
    // Arrange — a router error never names a missing REST endpoint.
    let error = ApiError::Router(RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: None,
        xpath: None,
    });

    // Act
    let unsupported = is_unsupported_rest_endpoint(&error, "home");

    // Assert
    assert!(!unsupported);
}

#[test]
fn router_error_does_not_fall_back_to_rest() {
    // Arrange — a router error is not a REST-only marker.
    let error = ApiError::Router(RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: None,
        xpath: None,
    });

    // Act
    let fallback = should_fallback_to_rest(&error);

    // Assert
    assert!(!fallback);
}

#[tokio::test(start_paused = true)]
async fn test_client_paces_login_and_read() {
    // Arrange
    let transport = RecordingTransport::new(vec![
        ok_response(fixture("login_success.json")),
        ok_response(fixture("xpath_value.json")),
    ]);
    let recorder = transport.recorder();
    // A non-default interval proves the pacer reads the config; 500 ms equals
    // `DEFAULT_MIN_REQUEST_INTERVAL`, so a hard-coded default would pass too.
    let settings = ClientConfig {
        min_request_interval: Duration::from_millis(750),
        ..config()
    };
    let mut client = Client::new(
        transport,
        settings,
        SequenceNonceSource::new(vec![NONCE, NONCE]),
    );

    // Act — two different client methods send one request each.
    client.login().await.expect("the login succeeds");
    client
        .get_value_by_xpath("Device/Status")
        .await
        .expect("the read succeeds");

    // Assert
    let instants = recorder.instants();
    assert_eq!(instants.len(), 2);
    let mut stamps = instants.into_iter();
    let login = stamps.next().expect("the login request is recorded");
    let read = stamps.next().expect("the read request is recorded");
    assert_eq!(read - login, Duration::from_millis(750));
}
