// SPDX-License-Identifier: MIT

use super::{auth_key_sha512, credential_sha512, next_request_id, sha512_hex};

const USER: &str = "admin";
const PASSWORD: &str = "s3cret";
const SERVER_NONCE: &str = "1717171717";
const REQUEST_ID: i64 = 0;
const CNONCE: u64 = 123_456;

// Expected values for the tuple (sha512(password), credential, auth-key).
//
// There is no oracle test that supplies this vector. The values come from the
// source formula (`client.py:172-197`) with:
//
// python3 -c "import hashlib as h; u='admin'; p='s3cret'; n='1717171717'; rid=0; c=123456; ph=h.sha512(p.encode()).hexdigest(); cr=h.sha512(f'{u}:{n}:{ph}'.encode()).hexdigest(); ak=h.sha512(f'{cr}:{rid}:{c}:JSON:/cgi/json-req'.encode()).hexdigest(); print(ph); print(cr); print(ak)"
//
// Output:
// 95c89addde506357ec5efd0ee41ac241efd6fb1009a7680c1501ea8170342b8cbf0f2d938b56295490f19f1fc5fa28d09b1584eaa09c9a6b2f777623299cd521
// ed01112425dafbe6594ef4a0e50622d1c25850352856d1acfc9bb00dd826fc17eeea14a0890901431bdcf5af6b193038c2977b90dfb078c497ee7f436b1440ee
// d73f15019953b6df99e4921c98bbe4dfeaadaf2bdd4087698b803e66915116475b5792aa65b2d4a35915d593bae4e89cc379ca258e20df8cb7898c133699f003
const EXPECTED_PASSWORD_HASH: &str = "95c89addde506357ec5efd0ee41ac241efd6fb1009a7680c1501ea8170342b8cbf0f2d938b56295490f19f1fc5fa28d09b1584eaa09c9a6b2f777623299cd521";
const EXPECTED_CREDENTIAL: &str = "ed01112425dafbe6594ef4a0e50622d1c25850352856d1acfc9bb00dd826fc17eeea14a0890901431bdcf5af6b193038c2977b90dfb078c497ee7f436b1440ee";
const EXPECTED_AUTH_KEY: &str = "d73f15019953b6df99e4921c98bbe4dfeaadaf2bdd4087698b803e66915116475b5792aa65b2d4a35915d593bae4e89cc379ca258e20df8cb7898c133699f003";

#[test]
fn test_auth_sha512_known_vector() {
    // Act
    let actual = {
        let password_hash = sha512_hex(PASSWORD);
        let credential = credential_sha512(USER, SERVER_NONCE, &password_hash);
        let auth_key = auth_key_sha512(&credential, REQUEST_ID, CNONCE);
        (password_hash, credential, auth_key)
    };

    // Assert
    assert_eq!(
        actual,
        (
            EXPECTED_PASSWORD_HASH.to_owned(),
            EXPECTED_CREDENTIAL.to_owned(),
            EXPECTED_AUTH_KEY.to_owned(),
        )
    );
}

#[test]
fn test_auth_one_password_byte_changes_every_digest() {
    // Arrange
    let baseline = sha512_hex(PASSWORD);
    let changed = sha512_hex("s3creu");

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
