#!/usr/bin/env python3
#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Emit the MD5, MD5_NONCE, SHA512 and NONE authentication vectors.

Oracle: python-sagemcom-api v1.6.0 = 3759c4c7c9d17a7d104587655f59173128aa16d1
Source: sagemcom_api/client.py:159-197 (RT28, RT29)
Command: python3 scripts/auth-vectors.py > fixtures/auth-vectors.json

The script is deterministic: fixed inputs, no randomness, hashlib digests.
"""

from __future__ import annotations

import hashlib
import json
import sys

ORACLE = (
    "python-sagemcom-api v1.6.0 = "
    "3759c4c7c9d17a7d104587655f59173128aa16d1"
)
COMMAND = "python3 scripts/auth-vectors.py"
API_ENDPOINT = "/cgi/json-req"

USER = "admin"
CREDENTIAL = "fixture-input"  # ggignore — non-secret test fixture
SERVER_NONCE = "1717171717"
REQUEST_ID = 0
CNONCE = 123456


def md5(value: str) -> str:
    """Return the lowercase hexadecimal MD5 digest of value."""
    return hashlib.md5(value.encode(), usedforsecurity=False).hexdigest()


def md5_vectors() -> dict[str, str]:
    """Return the MD5 password hash, credential and auth key."""
    password_hash = md5(CREDENTIAL)
    credential = md5(f"{USER}:{SERVER_NONCE}:{password_hash}")
    auth_key = md5(
        f"{credential}:{REQUEST_ID}:{CNONCE}:JSON:{API_ENDPOINT}"
    )
    return {
        "password_hash": password_hash,
        "credential": credential,
        "auth_key": auth_key,
    }


def md5_nonce_vectors() -> dict[str, str]:
    """Return the MD5_NONCE password hash and its shared auth value.

    The oracle's __generate_hash ignores its input for MD5_NONCE and
    returns __generate_md5_nonce_hash() for both the credential and the
    auth key, so both fields carry the same value (client.py:159-197).
    """
    password_hash = md5(CREDENTIAL)
    inner = md5(f"{USER}::{password_hash}")
    shared = md5(f"{inner}:0:{CNONCE}:JSON:{API_ENDPOINT}")
    return {
        "password_hash": password_hash,
        "credential": shared,
        "auth_key": shared,
    }


def sha512_vectors() -> dict[str, str]:
    """Return the SHA512 password hash, credential and auth key."""
    password_hash = hashlib.sha512(CREDENTIAL.encode()).hexdigest()
    credential = hashlib.sha512(
        f"{USER}:{SERVER_NONCE}:{password_hash}".encode()
    ).hexdigest()
    auth_key = hashlib.sha512(
        f"{credential}:{REQUEST_ID}:{CNONCE}:JSON:{API_ENDPOINT}".encode()
    ).hexdigest()
    return {
        "password_hash": password_hash,
        "credential": credential,
        "auth_key": auth_key,
    }


def none_vectors() -> dict[str, str]:
    """Return the NONE auth key, which is the composed input unchanged.

    The oracle's passthrough performs no hash, so only the auth key is
    recorded (client.py:184-187).
    """
    auth_key = (
        f"{USER}:{SERVER_NONCE}:{CREDENTIAL}:"
        f"{REQUEST_ID}:{CNONCE}:JSON:{API_ENDPOINT}"
    )
    return {
        "auth_key": auth_key,
    }


def main() -> None:
    """Write the vector document to standard output."""
    document = {
        "oracle": ORACLE,
        "command": COMMAND,
        "input": {
            "user": USER,
            "credential": CREDENTIAL,
            "server_nonce": SERVER_NONCE,
            "request_id": REQUEST_ID,
            "cnonce": CNONCE,
        },
        "methods": {
            "MD5": md5_vectors(),
            "MD5_NONCE": md5_nonce_vectors(),
            "SHA512": sha512_vectors(),
            "NONE": none_vectors(),
        },
    }
    sys.stdout.write(json.dumps(document, indent=2) + "\n")


if __name__ == "__main__":
    main()
