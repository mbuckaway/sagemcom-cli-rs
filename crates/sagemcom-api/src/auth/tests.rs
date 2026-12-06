// SPDX-License-Identifier: MIT

use super::{auth_key_sha512, credential_sha512, next_request_id, sha512_hex};

const USER: &str = "admin";
const CREDENTIAL: &str = "fixture-input"; // ggignore — non-secret test fixture
const SERVER_NONCE: &str = "1717171717";
const REQUEST_ID: i64 = 0;
const CNONCE: u64 = 123_456;

// Expected values for the tuple (sha512(credential), credential, auth-key).
//
// There is no oracle test that supplies this vector. The values come from the
// source formula (`client.py:172-197`) with:
//
// python3 -c "import hashlib as h; u='admin'; p='fixture-input'; n='1717171717'; rid=0; c=123456; ph=h.sha512(p.encode()).hexdigest(); cr=h.sha512(f'{u}:{n}:{ph}'.encode()).hexdigest(); ak=h.sha512(f'{cr}:{rid}:{c}:JSON:/cgi/json-req'.encode()).hexdigest(); print(ph); print(cr); print(ak)"
//
// Output:
// 52feb38340728fe735f7f307fed28e7766c50591bcce0d736ca9f82eac1735f4973858c98ef6fc86a3d8b74b01cd977dba3c6a394bbd235c6108d749b61afd04
// 001fab065c4943328fcfc9fbb4e10cfbebd39b0c0cacf5c21e75cf2f4865a7d9ebffbec2b56f4545314fc31b95c294f576ba3e2fbaf47b4ef595815e2159930b
// dae250bf2f38d33fd3b74d4f20da776b2e2634f46def4796c4c07ac4a019c5b6010f9a159e32497df825aaf991c0c28b3821611e2740a756e2fee41e0d9b7230
const EXPECTED_INPUT_HASH: &str = "52feb38340728fe735f7f307fed28e7766c50591bcce0d736ca9f82eac1735f4973858c98ef6fc86a3d8b74b01cd977dba3c6a394bbd235c6108d749b61afd04";
const EXPECTED_CREDENTIAL: &str = "001fab065c4943328fcfc9fbb4e10cfbebd39b0c0cacf5c21e75cf2f4865a7d9ebffbec2b56f4545314fc31b95c294f576ba3e2fbaf47b4ef595815e2159930b";
const EXPECTED_AUTH_KEY: &str = "dae250bf2f38d33fd3b74d4f20da776b2e2634f46def4796c4c07ac4a019c5b6010f9a159e32497df825aaf991c0c28b3821611e2740a756e2fee41e0d9b7230";

#[test]
fn test_auth_sha512_known_vector() {
    // Act
    let actual = {
        let password_hash = sha512_hex(CREDENTIAL);
        let credential = credential_sha512(USER, SERVER_NONCE, &password_hash);
        let auth_key = auth_key_sha512(&credential, REQUEST_ID, CNONCE);
        (password_hash, credential, auth_key)
    };

    // Assert
    assert_eq!(
        actual,
        (
            EXPECTED_INPUT_HASH.to_owned(),
            EXPECTED_CREDENTIAL.to_owned(),
            EXPECTED_AUTH_KEY.to_owned(),
        )
    );
}

#[test]
fn test_auth_one_password_byte_changes_every_digest() {
    // Arrange
    let baseline = sha512_hex(CREDENTIAL);
    let changed = sha512_hex("fixture-inpuT");

    // Act
    let baseline_credential = credential_sha512(USER, SERVER_NONCE, &baseline);
    let changed_credential = credential_sha512(USER, SERVER_NONCE, &changed);
    let baseline_auth_key = auth_key_sha512(&baseline_credential, REQUEST_ID, CNONCE);
    let changed_auth_key = auth_key_sha512(&changed_credential, REQUEST_ID, CNONCE);

    // Assert
    assert_ne!(baseline, changed);
    assert_ne!(baseline_credential, changed_credential);
    assert_ne!(baseline_auth_key, changed_auth_key);
}

#[test]
fn request_id_wrap_saltrouter() {
    // Arrange — the last two ids of the saltrouter 32-bit range.
    let limit = i64::from(u32::MAX);

    // Act
    let last = next_request_id(limit - 1, true);
    let wrapped = next_request_id(limit, true);
    let api_next = next_request_id(limit, false);

    // Assert
    assert_eq!(last, limit);
    assert_eq!(wrapped, 1);
    assert_eq!(api_next, limit + 1);
}

#[test]
fn request_id_api_saturates() {
    // Arrange — the API mode has no wrap bound, so it saturates instead.

    // Act
    let next = next_request_id(i64::MAX, false);

    // Assert
    assert_eq!(next, i64::MAX);
}
