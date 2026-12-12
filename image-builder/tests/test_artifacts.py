#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Unit tests for payload artifact download and verification."""

import hashlib
import json
import re
from pathlib import Path
from unittest.mock import call, patch

import pytest

from orangepi_image import artifacts, download
from tests.support import completed, completed_bytes

DIGEST = "a" * 64
OTHER_DIGEST = "b" * 64


def _sha(text: bytes) -> str:
    """Return the SHA-256 digest of bytes."""
    return hashlib.sha256(text).hexdigest()


def test_sagemcom_asset_name_returns_expected_name() -> None:
    """The ``.deb`` name follows the release asset convention."""
    assert artifacts.sagemcom_asset_name("1.1.0") == "sagemcom_1.1.0_armhf.deb"


def test_sagemcom_deb_url_returns_release_asset_url() -> None:
    """The ``.deb`` URL points at the tagged release asset."""
    assert artifacts.sagemcom_deb_url("1.1.0") == (
        "https://github.com/mbuckaway/sagemcom-cli-rs/releases/download/v1.1.0/"
        "sagemcom_1.1.0_armhf.deb"
    )


def test_sagemcom_sums_url_returns_checksum_url() -> None:
    """The checksum URL points at the tagged ``SHA256SUMS`` asset."""
    assert artifacts.sagemcom_sums_url("1.1.0") == (
        "https://github.com/mbuckaway/sagemcom-cli-rs/releases/download/v1.1.0/SHA256SUMS"
    )


@pytest.mark.parametrize("version", ["v1.0.2", "1.0.2"])
def test_adguard_url_accepts_version_with_or_without_v(version: str) -> None:
    """The AdGuard URL adds exactly one leading ``v``."""
    assert artifacts.adguard_url(version) == (
        "https://github.com/AdguardTeam/AdGuardHome/releases/download/v1.0.2/"
        "AdGuardHome_linux_armv7.tar.gz"
    )


def test_resolve_sagemcom_version_returns_tag_without_v() -> None:
    """The latest release tag is returned without its leading ``v``."""
    payload = json.dumps({"tag_name": "v1.1.0"})
    with patch("subprocess.run", return_value=completed_bytes(payload.encode())) as mock_run:
        result = artifacts.resolve_sagemcom_version()
    assert result == "1.1.0"
    mock_run.assert_called_once_with(
        ["curl", "-fsSL", artifacts.SAGEMCOM_LATEST_URL],
        check=False,
        capture_output=True,
        text=False,
    )


def test_resolve_sagemcom_version_invalid_json_raises() -> None:
    """Invalid release metadata raises a metadata error."""
    with patch("subprocess.run", return_value=completed_bytes(b"not json")):
        with pytest.raises(
            artifacts.ReleaseMetadataError,
            match=re.escape("Could not read a release tag"),
        ):
            artifacts.resolve_sagemcom_version()


@pytest.mark.parametrize(
    "payload",
    ["[]", "{}", '{"tag_name": 5}', '{"tag_name": "v"}', '{"tag_name": ""}'],
)
def test_resolve_sagemcom_version_unusable_tag_raises(payload: str) -> None:
    """Metadata without a non-empty tag raises a metadata error."""
    with patch("subprocess.run", return_value=completed_bytes(payload.encode())):
        with pytest.raises(
            artifacts.ReleaseMetadataError,
            match=re.escape("Could not read a release tag"),
        ):
            artifacts.resolve_sagemcom_version()


def test_resolve_sagemcom_version_dry_run_returns_placeholder(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the request and returns a placeholder version."""
    with patch("subprocess.run") as mock_run:
        result = artifacts.resolve_sagemcom_version(dry_run=True)
    assert result == "latest"
    assert f"+ curl -fsSL {artifacts.SAGEMCOM_LATEST_URL}\n" in capsys.readouterr().out
    mock_run.assert_not_called()


def test_parse_sha256sums_plain_entry_returns_digest() -> None:
    """A two-field checksum line returns its digest."""
    assert artifacts.parse_sha256sums(f"{DIGEST}  file.deb\n", "file.deb") == DIGEST


def test_parse_sha256sums_binary_marker_returns_digest() -> None:
    """A binary-mode marker before the file name is ignored."""
    assert artifacts.parse_sha256sums(f"{DIGEST} *file.deb\n", "file.deb") == DIGEST


def test_parse_sha256sums_multiple_entries_returns_matching_digest() -> None:
    """The digest for the requested file is returned."""
    text = f"{DIGEST}  first.deb\n{OTHER_DIGEST}  second.deb\n"
    assert artifacts.parse_sha256sums(text, "second.deb") == OTHER_DIGEST


def test_parse_sha256sums_uppercase_digest_returns_lowercase() -> None:
    """The digest is normalized to lowercase."""
    assert artifacts.parse_sha256sums(f"{DIGEST.upper()}  file.deb\n", "file.deb") == DIGEST


def test_parse_sha256sums_skips_malformed_line() -> None:
    """A line with an unexpected field count is skipped."""
    text = f"garbage\n{DIGEST}  file.deb\n"
    assert artifacts.parse_sha256sums(text, "file.deb") == DIGEST


@pytest.mark.parametrize("text", ["", f"{DIGEST}  other.deb\n"])
def test_parse_sha256sums_missing_entry_raises(text: str) -> None:
    """A checksum file without the requested file raises an error."""
    with pytest.raises(
        artifacts.SumsEntryError,
        match=re.escape("No SHA256SUMS entry for file.deb"),
    ):
        artifacts.parse_sha256sums(text, "file.deb")


def test_download_sagemcom_returns_verified_path(tmp_path: Path) -> None:
    """The ``.deb`` is downloaded and checked against ``SHA256SUMS``."""
    content = b"deb"
    name = artifacts.sagemcom_asset_name("1.1.0")
    destination = tmp_path / name
    destination.write_bytes(content)
    expected = _sha(content)
    outputs = [completed_bytes(f"{expected}  {name}\n".encode()), completed()]
    with patch("subprocess.run", side_effect=outputs) as mock_run:
        result = artifacts.download_sagemcom("1.1.0", tmp_path)
    assert result == destination
    assert mock_run.call_args_list == [
        call(
            ["curl", "-fsSL", artifacts.sagemcom_sums_url("1.1.0")],
            check=False,
            capture_output=True,
            text=False,
        ),
        call(
            ["curl", "-fL", "-o", str(destination), artifacts.sagemcom_deb_url("1.1.0")],
            check=False,
            capture_output=False,
            text=True,
        ),
    ]


def test_download_sagemcom_missing_sums_entry_raises(tmp_path: Path) -> None:
    """A missing ``SHA256SUMS`` entry stops before the download."""
    with patch("subprocess.run", return_value=completed_bytes(b"")) as mock_run:
        with pytest.raises(artifacts.SumsEntryError, match=re.escape("No SHA256SUMS entry")):
            artifacts.download_sagemcom("1.1.0", tmp_path)
    assert mock_run.call_args_list == [
        call(
            ["curl", "-fsSL", artifacts.sagemcom_sums_url("1.1.0")],
            check=False,
            capture_output=True,
            text=False,
        ),
    ]


def test_download_sagemcom_checksum_mismatch_raises(tmp_path: Path) -> None:
    """A ``.deb`` with the wrong digest raises a checksum error."""
    name = artifacts.sagemcom_asset_name("1.1.0")
    (tmp_path / name).write_bytes(b"deb")
    outputs = [completed_bytes(f"{DIGEST}  {name}\n".encode()), completed()]
    with patch("subprocess.run", side_effect=outputs):
        with pytest.raises(download.ChecksumError, match=re.escape("SHA-256 mismatch")):
            artifacts.download_sagemcom("1.1.0", tmp_path)


def test_download_sagemcom_dry_run_prints_commands(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the checksum and artifact downloads."""
    with patch("subprocess.run") as mock_run:
        result = artifacts.download_sagemcom("1.1.0", tmp_path, dry_run=True)
    output = capsys.readouterr().out
    assert result == tmp_path / "sagemcom_1.1.0_armhf.deb"
    assert f"+ curl -fsSL {artifacts.sagemcom_sums_url('1.1.0')}\n" in output
    assert f"+ curl -fL -o {result} {artifacts.sagemcom_deb_url('1.1.0')}\n" in output
    mock_run.assert_not_called()


def test_download_adguard_unknown_version_raises(tmp_path: Path) -> None:
    """A version without a pinned digest raises before any download."""
    with pytest.raises(
        artifacts.UnknownAdguardVersionError,
        match=re.escape("No pinned SHA-256 digest"),
    ):
        artifacts.download_adguard("v9.9.9", tmp_path)


def test_download_adguard_returns_extracted_binary(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The tarball is verified and the binary is extracted."""
    content = b"tar"
    expected = _sha(content)
    monkeypatch.setitem(artifacts.ADGUARD_SHA256, "9.9.9", expected)
    archive = tmp_path / "AdGuardHome_linux_armv7.tar.gz"
    archive.write_bytes(content)
    binary = tmp_path / "adguard" / "AdGuardHome" / "AdGuardHome"
    binary.parent.mkdir(parents=True)
    binary.write_bytes(b"bin")
    outputs = [completed(), completed()]
    with patch("subprocess.run", side_effect=outputs) as mock_run:
        result = artifacts.download_adguard("v9.9.9", tmp_path)
    assert result == binary
    assert mock_run.call_args_list == [
        call(
            [
                "curl",
                "-fL",
                "-o",
                str(archive),
                artifacts.adguard_url("v9.9.9"),
            ],
            check=False,
            capture_output=False,
            text=True,
        ),
        call(
            [
                "tar",
                "-xzf",
                str(archive),
                "-C",
                str(tmp_path / "adguard"),
                "AdGuardHome/AdGuardHome",
            ],
            check=False,
            capture_output=False,
            text=True,
        ),
    ]


def test_download_adguard_missing_binary_raises(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An archive without the expected member raises an error."""
    content = b"tar"
    monkeypatch.setitem(artifacts.ADGUARD_SHA256, "9.9.9", _sha(content))
    (tmp_path / "AdGuardHome_linux_armv7.tar.gz").write_bytes(content)
    with patch("subprocess.run", return_value=completed()):
        with pytest.raises(
            artifacts.MissingBinaryError,
            match=re.escape("Archive member is missing"),
        ):
            artifacts.download_adguard("v9.9.9", tmp_path)


def test_download_adguard_dry_run_prints_commands(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the download and extraction commands."""
    with patch("subprocess.run") as mock_run:
        result = artifacts.download_adguard("v1.0.2", tmp_path, dry_run=True)
    output = capsys.readouterr().out
    assert result == tmp_path / "adguard" / "AdGuardHome" / "AdGuardHome"
    assert f"+ curl -fL -o {tmp_path / 'AdGuardHome_linux_armv7.tar.gz'}" in output
    assert "+ tar -xzf" in output
    mock_run.assert_not_called()


def test_artifacts_defaults_to_no_payload() -> None:
    """An empty artifact set has no payload paths."""
    assert artifacts.Artifacts() == artifacts.Artifacts(
        sagemcom_deb=None,
        adguard_binary=None,
    )
