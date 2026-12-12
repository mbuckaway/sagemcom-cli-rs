#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Download and verify the pre-built payload artifacts.

The payload is the sagemcom CLI ``.deb`` and the AdGuard Home armv7 binary.
Both are downloaded from their GitHub releases and checked with SHA-256
before they enter the image.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import TYPE_CHECKING

from orangepi_image.download import fetch_file, fetch_text, verify_sha256
from orangepi_image.shell import run

if TYPE_CHECKING:
    from pathlib import Path

SAGEMCOM_REPO = "mbuckaway/sagemcom-cli-rs"
SAGEMCOM_LATEST_URL = f"https://api.github.com/repos/{SAGEMCOM_REPO}/releases/latest"
SAGEMCOM_RELEASE_BASE = f"https://github.com/{SAGEMCOM_REPO}/releases/download"
ADGUARD_RELEASE_BASE = "https://github.com/AdguardTeam/AdGuardHome/releases/download"
DEFAULT_ADGUARD_VERSION = "v1.0.2"
ADGUARD_SHA256 = {
    "1.0.2": "4b201f55f605b628f0e6a0d212fdafe34bc4fcf1a366fd67820a7c1823e331d2",
}
_ADGUARD_ARCHIVE = "AdGuardHome_linux_armv7.tar.gz"
_ADGUARD_MEMBER = "AdGuardHome/AdGuardHome"
_SUMS_FIELDS = 2


class ArtifactError(RuntimeError):
    """Raised when an artifact cannot be downloaded or verified."""


class ReleaseMetadataError(ArtifactError):
    """Raised when the GitHub release metadata has no usable tag."""

    def __init__(self, url: str) -> None:
        """Record the metadata URL."""
        self.url = url
        super().__init__(f"Could not read a release tag from {url}")


class SumsEntryError(ArtifactError):
    """Raised when ``SHA256SUMS`` has no entry for an artifact."""

    def __init__(self, filename: str) -> None:
        """Record the artifact file name."""
        self.filename = filename
        super().__init__(f"No SHA256SUMS entry for {filename}")


class UnknownAdguardVersionError(ArtifactError):
    """Raised when no pinned digest exists for an AdGuard Home release."""

    def __init__(self, version: str) -> None:
        """Record the unsupported release version."""
        self.version = version
        super().__init__(f"No pinned SHA-256 digest for AdGuard Home {version}")


class MissingBinaryError(ArtifactError):
    """Raised when the AdGuard Home archive lacks the expected binary."""

    def __init__(self) -> None:
        """Use a fixed message for the missing archive member."""
        super().__init__(f"Archive member is missing: {_ADGUARD_MEMBER}")


@dataclass(frozen=True)
class Artifacts:
    """Paths to the payload artifacts included in the image."""

    sagemcom_deb: Path | None = None
    adguard_binary: Path | None = None


def sagemcom_asset_name(version: str) -> str:
    """Return the sagemcom ``.deb`` file name for a release version.

    Args:
        version: Version without a leading ``v``.

    Returns:
        The release asset file name.

    """
    return f"sagemcom_{version}_armhf.deb"


def sagemcom_deb_url(version: str) -> str:
    """Return the sagemcom ``.deb`` download URL.

    Args:
        version: Version without a leading ``v``.

    Returns:
        The release asset URL.

    """
    return f"{SAGEMCOM_RELEASE_BASE}/v{version}/{sagemcom_asset_name(version)}"


def sagemcom_sums_url(version: str) -> str:
    """Return the sagemcom ``SHA256SUMS`` URL.

    Args:
        version: Version without a leading ``v``.

    Returns:
        The checksum asset URL.

    """
    return f"{SAGEMCOM_RELEASE_BASE}/v{version}/SHA256SUMS"


def adguard_url(version: str) -> str:
    """Return the AdGuard Home armv7 tarball URL.

    Args:
        version: Release version with or without a leading ``v``.

    Returns:
        The release asset URL.

    """
    release = _normalise_version(version)
    return f"{ADGUARD_RELEASE_BASE}/v{release}/{_ADGUARD_ARCHIVE}"


def resolve_sagemcom_version(*, dry_run: bool = False) -> str:
    """Return the latest sagemcom CLI release version.

    Args:
        dry_run: Print the request instead of running it.

    Returns:
        The release version without a leading ``v``. Dry-run mode returns
        ``latest`` because no response is read.

    Raises:
        ReleaseMetadataError: If the release metadata has no usable tag.

    """
    text = fetch_text(SAGEMCOM_LATEST_URL, dry_run=dry_run)
    if dry_run:
        return "latest"
    try:
        payload: object = json.loads(text)
    except json.JSONDecodeError as exc:
        raise ReleaseMetadataError(SAGEMCOM_LATEST_URL) from exc
    tag = payload.get("tag_name") if isinstance(payload, dict) else None
    if not isinstance(tag, str) or not tag.removeprefix("v"):
        raise ReleaseMetadataError(SAGEMCOM_LATEST_URL)
    return tag.removeprefix("v")


def parse_sha256sums(text: str, filename: str) -> str:
    """Return the digest for a file listed in ``SHA256SUMS``.

    Args:
        text: Contents of a ``SHA256SUMS`` file.
        filename: Artifact name to find.

    Returns:
        The lowercase digest.

    Raises:
        SumsEntryError: If the file has no entry for ``filename``.

    """
    for line in text.splitlines():
        fields = line.split()
        if len(fields) == _SUMS_FIELDS and fields[1].removeprefix("*") == filename:
            return fields[0].lower()
    raise SumsEntryError(filename)


def download_sagemcom(version: str, work_dir: Path, *, dry_run: bool = False) -> Path:
    """Download and verify the sagemcom CLI ``.deb``.

    Args:
        version: Release version without a leading ``v``.
        work_dir: Directory for downloaded files.
        dry_run: Print the commands instead of running them.

    Returns:
        The verified ``.deb`` path.

    Raises:
        SumsEntryError: If ``SHA256SUMS`` has no entry for the ``.deb``.
        ChecksumError: If the ``.deb`` does not match its digest.

    """
    name = sagemcom_asset_name(version)
    destination = work_dir / name
    sums = fetch_text(sagemcom_sums_url(version), dry_run=dry_run)
    expected = "" if dry_run else parse_sha256sums(sums, name)
    fetch_file(sagemcom_deb_url(version), destination, dry_run=dry_run)
    if not dry_run:
        verify_sha256(destination, expected)
    return destination


def download_adguard(version: str, work_dir: Path, *, dry_run: bool = False) -> Path:
    """Download, verify, and extract the AdGuard Home binary.

    Args:
        version: Release version with or without a leading ``v``.
        work_dir: Directory for downloaded and extracted files.
        dry_run: Print the commands instead of running them.

    Returns:
        The extracted ``AdGuardHome`` binary path.

    Raises:
        UnknownAdguardVersionError: If no pinned digest exists for the version.
        ChecksumError: If the tarball does not match its pinned digest.
        MissingBinaryError: If the archive lacks the expected binary.

    """
    expected = ADGUARD_SHA256.get(_normalise_version(version))
    if expected is None:
        raise UnknownAdguardVersionError(version)
    archive = work_dir / _ADGUARD_ARCHIVE
    fetch_file(adguard_url(version), archive, dry_run=dry_run)
    if not dry_run:
        verify_sha256(archive, expected)
    extract_dir = work_dir / "adguard"
    if not dry_run:
        extract_dir.mkdir(parents=True, exist_ok=True)
    run(
        ["tar", "-xzf", str(archive), "-C", str(extract_dir), _ADGUARD_MEMBER],
        dry_run=dry_run,
    )
    binary = extract_dir / _ADGUARD_MEMBER
    if not dry_run and not binary.is_file():
        raise MissingBinaryError
    return binary


def _normalise_version(version: str) -> str:
    """Return a version without a leading ``v``."""
    return version.removeprefix("v")
