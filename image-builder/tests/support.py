#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Shared helpers for the unit tests."""

import subprocess


def completed(
    stdout: str = "",
    returncode: int = 0,
    stderr: str = "",
) -> subprocess.CompletedProcess[str]:
    """Return a completed-process result for a mocked command."""
    return subprocess.CompletedProcess(
        args=["command"],
        returncode=returncode,
        stdout=stdout,
        stderr=stderr,
    )


def completed_bytes(
    stdout: bytes = b"",
    returncode: int = 0,
    stderr: bytes = b"",
) -> subprocess.CompletedProcess[bytes]:
    """Return a completed-process result with byte output for a mocked command."""
    return subprocess.CompletedProcess(
        args=["command"],
        returncode=returncode,
        stdout=stdout,
        stderr=stderr,
    )
