# sagemcom-api

Provide a typed async client for the Sagemcom F@st modem web API.

## Features

- Log in and log out with the legacy digest methods and the REST endpoints.
- Read one xpath, read many, write one, write many, and read typed models.
- Run one arbitrary raw XMO action or a batch, with one positional outcome per action.
- Keep the network behind the `Transport` trait; `ReqwestTransport` implements it.
- Redact the password, the auth key and the session credentials from `Debug` output.

## Example

Build one `getValue` action and serialize it. The example needs no network.

```rust
use sagemcom_api::Action;

let action = Action::get_value("Device/DeviceInfo/SerialNumber");
let wire = serde_json::to_value(&action)?;

assert_eq!(wire.get("method"), Some(&serde_json::json!("getValue")));
assert!(wire.get("id").is_none());
# Ok::<(), serde_json::Error>(())
```

The transport-backed examples, including the loopback fake modem, live in the crate tests.
