#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Resolve, download, and verify the Armbian base image.

The current image is resolved through the Armbian download redirect. A
pinned URL or a local image may replace the resolution step. Every download
is checked with SHA-256, and compressed images are checked with ``xz -t``
before use.
"""

from __future__ import annotations

import hashlib
import re
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import urlparse

from orangepi_image.shell import run

BASE_IMAGE_URL = "https://dl.armbian.com/orangepizero/Resolute_current_minimal"
PINNED_IMAGE_URL = (
    "https://github.com/armbian/community/releases/download/26.11.0-trunk.137/"
    "Armbian_community_26.11.0-trunk.137_Orangepizero_resolute_current_6.18.64_minimal.img.xz"
)
PINNED_SHA256 = "174775898a9be84db802985db66ea3affae517d89f4142260d874794053d65e8"
_CHUNK_SIZE = 1024 * 1024
_SHA256_TOKEN = re.compile(r"\b[0-9a-fA-F]{64}\b")


class DownloadError(RuntimeError):
    """Raised when the base image cannot be resolved, fetched, or verified."""


class ImageNotFoundError(DownloadError):
    """Raised when a local base image path does not exist."""

    def __init__(self, path: Path) -> None:
        """Record the missing path."""
        self.path = path
        super().__init__(f"Base image not found: {path}")


class ShaParseError(DownloadError):
    """Raised when a checksum file has no SHA-256 digest."""

    def __init__(self) -> None:
        """Use a fixed message for every unparseable checksum file."""
        super().__init__("No 64-character SHA-256 digest found")


class ChecksumError(DownloadError):
    """Raised when a downloaded file does not match its SHA-256 digest."""

    def __init__(self, path: Path, expected: str, actual: str) -> None:
        """Record the file, the expected digest, and the actual digest."""
        self.path = path
        self.expected = expected
        self.actual = actual
        super().__init__(f"SHA-256 mismatch for {path}: expected {expected}, got {actual}")


@dataclass(frozen=True)
class BaseImage:
    """A decompressed base image and the SHA-256 of its source archive."""

    path: Path
    sha256: str


def parse_sha256(text: str) -> str:
    """Return the last 64-hex-digit digest in a checksum file.

    Args:
        text: Contents of a ``.sha`` file, possibly with a file name.

    Returns:
        The lowercase digest.

    Raises:
        ShaParseError: If the text contains no 64-hex-digit token.

    """
    tokens: list[str] = _SHA256_TOKEN.findall(text)
    if not tokens:
        raise ShaParseError
    return tokens[-1].lower()


def sha256_file(path: Path) -> str:
    """Return the lowercase SHA-256 digest of a file.

    Args:
        path: File to hash.

    Returns:
        The hexadecimal digest.

    """
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(_CHUNK_SIZE), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify_sha256(path: Path, expected: str) -> str:
    """Check a file against an expected SHA-256 digest.

    Args:
        path: File to verify.
        expected: Expected hexadecimal digest.

    Returns:
        The actual lowercase digest.

    Raises:
        ChecksumError: If the actual digest differs from ``expected``.

    """
    actual = sha256_file(path)
    if actual != expected.lower():
        raise ChecksumError(path, expected.lower(), actual)
    return actual


def verify_xz(path: Path, *, dry_run: bool = False) -> None:
    """Check an ``.img.xz`` archive with ``xz -t``.

    Args:
        path: Compressed image archive.
        dry_run: Print the command instead of running it.

    """
    run(["xz", "-t", str(path)], dry_run=dry_run)


def fetch_text(url: str, *, dry_run: bool = False) -> str:
    """Fetch a short text resource with curl.

    Args:
        url: Resource URL.
        dry_run: Print the command instead of running it.

    Returns:
        The response body.

    """
    return run(["curl", "-fsSL", url], dry_run=dry_run, capture=True)


def fetch_file(url: str, destination: Path, *, dry_run: bool = False) -> Path:
    """Download a URL to a file with curl.

    Args:
        url: Resource URL.
        destination: File to write.
        dry_run: Print the command instead of running it.

    Returns:
        The destination path.

    """
    run(["curl", "-fL", "-o", str(destination), url], dry_run=dry_run)
    return destination


def sha_url(url: str) -> str:
    """Return the companion ``.sha`` URL for an image URL.

    Args:
        url: Image URL.

    Returns:
        The checksum URL.

    """
    return f"{url}.sha"


def resolve_current_image_url(*, dry_run: bool = False) -> str:
    """Resolve the current Armbian image redirect to its final URL.

    Args:
        dry_run: Print the command instead of running it.

    Returns:
        The final URL reported by curl.

    """
    output = run(
        [
            "curl",
            "-fsSIL",
            "-o",
            "/dev/null",
            "-w",
            "%{url_effective}",
            BASE_IMAGE_URL,
        ],
        dry_run=dry_run,
        capture=True,
    )
    return output.strip()


def decompress(archive: Path, *, dry_run: bool = False) -> Path:
    """Decompress an ``.xz`` archive while keeping the archive.

    Args:
        archive: Compressed archive path.
        dry_run: Print the command instead of running it.

    Returns:
        The path without the ``.xz`` suffix.

    """
    target = archive.with_name(archive.name.removesuffix(".xz"))
    run(["xz", "-dk", str(archive)], dry_run=dry_run)
    return target


def obtain_base_image(
    *,
    image: Path | None,
    image_url: str | None,
    work_dir: Path,
    dry_run: bool = False,
) -> BaseImage:
    """Return a decompressed base image and its source SHA-256.

    Args:
        image: Local image path that replaces the download step.
        image_url: Pinned image URL that replaces resolution.
        work_dir: Directory for downloaded files.
        dry_run: Print the commands instead of running them.

    Returns:
        The decompressed image path and the SHA-256 of its source archive.

    Raises:
        ImageNotFoundError: If a local image path does not exist.
        ShaParseError: If the checksum file has no SHA-256 digest.
        ChecksumError: If the image does not match its checksum.

    """
    if image is not None:
        return _local_image(image, dry_run=dry_run)
    url = image_url or resolve_current_image_url(dry_run=dry_run) or BASE_IMAGE_URL
    return _download_image(url, work_dir, dry_run=dry_run)


def _local_image(image: Path, *, dry_run: bool) -> BaseImage:
    """Return a verified local image and its digest."""
    if not dry_run and not image.is_file():
        raise ImageNotFoundError(image)
    path = image
    if image.name.endswith(".xz"):
        verify_xz(image, dry_run=dry_run)
        path = decompress(image, dry_run=dry_run)
    digest = "" if dry_run else sha256_file(image)
    return BaseImage(path=path, sha256=digest)


def _download_image(url: str, work_dir: Path, *, dry_run: bool) -> BaseImage:
    """Download, verify, and decompress an image URL."""
    archive = work_dir / _image_name(url)
    sha_text = fetch_text(sha_url(url), dry_run=dry_run)
    expected = "" if dry_run else parse_sha256(sha_text)
    fetch_file(url, archive, dry_run=dry_run)
    if not dry_run:
        verify_sha256(archive, expected)
    path = archive
    if archive.name.endswith(".xz"):
        verify_xz(archive, dry_run=dry_run)
        path = decompress(archive, dry_run=dry_run)
    return BaseImage(path=path, sha256=expected)


def _image_name(url: str) -> str:
    """Return the download file name for an image URL."""
    name = Path(urlparse(url).path).name
    if name.endswith((".img.xz", ".img")):
        return name
    return "base.img.xz"
