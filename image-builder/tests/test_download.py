#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Unit tests for base image resolution, download, and verification."""

import hashlib
import re
from pathlib import Path
from unittest.mock import call, patch
from urllib.parse import urlparse

import pytest

from orangepi_image import download
from tests.support import completed, completed_bytes

DIGEST = "a" * 64
OTHER_DIGEST = "b" * 64
PINNED_NAME = Path(urlparse(download.PINNED_IMAGE_URL).path).name


def _sha(text: bytes) -> str:
    """Return the SHA-256 digest of bytes."""
    return hashlib.sha256(text).hexdigest()


def test_pinned_reference_matches_specification() -> None:
    """The pinned image URL and digest match the documented reference."""
    assert download.PINNED_IMAGE_URL == (
        "https://github.com/armbian/community/releases/download/26.11.0-trunk.137/"
        "Armbian_community_26.11.0-trunk.137_Orangepizero_resolute_current_6.18.64_minimal.img.xz"
    )
    assert download.PINNED_SHA256 == (
        "174775898a9be84db802985db66ea3affae517d89f4142260d874794053d65e8"
    )


def test_parse_sha256_plain_digest_returns_digest() -> None:
    """A bare digest is returned unchanged."""
    assert download.parse_sha256(DIGEST) == DIGEST


def test_parse_sha256_digest_with_filename_returns_digest() -> None:
    """A digest followed by a file name returns the digest."""
    assert download.parse_sha256(f"{DIGEST}  image.img.xz") == DIGEST


def test_parse_sha256_multiple_digests_returns_last() -> None:
    """The last digest in the text wins."""
    text = f"{DIGEST}  first\n{OTHER_DIGEST}  second\n"
    assert download.parse_sha256(text) == OTHER_DIGEST


def test_parse_sha256_uppercase_digest_returns_lowercase() -> None:
    """An uppercase digest is normalized to lowercase."""
    assert download.parse_sha256(DIGEST.upper()) == DIGEST


@pytest.mark.parametrize("text", ["", "a" * 63, "a" * 65])
def test_parse_sha256_invalid_text_raises_sha_parse_error(text: str) -> None:
    """Text without a 64-character digest raises a parse error."""
    with pytest.raises(
        download.ShaParseError,
        match=re.escape("No 64-character SHA-256 digest found"),
    ):
        download.parse_sha256(text)


def test_sha256_file_returns_known_digest(tmp_path: Path) -> None:
    """The file digest matches hashlib for the same bytes."""
    path = tmp_path / "data"
    path.write_bytes(b"abc")
    assert download.sha256_file(path) == _sha(b"abc")


def test_verify_sha256_matching_digest_returns_actual(tmp_path: Path) -> None:
    """A matching digest returns the actual digest."""
    path = tmp_path / "data"
    path.write_bytes(b"abc")
    assert download.verify_sha256(path, _sha(b"abc")) == _sha(b"abc")


def test_verify_sha256_mismatch_raises_checksum_error(tmp_path: Path) -> None:
    """A mismatch raises an error that names both digests."""
    path = tmp_path / "data"
    path.write_bytes(b"abc")
    with pytest.raises(
        download.ChecksumError,
        match=re.escape(f"expected {DIGEST}, got {_sha(b'abc')}"),
    ):
        download.verify_sha256(path, DIGEST)


def test_verify_xz_runs_xz_test(tmp_path: Path) -> None:
    """Verification runs ``xz -t`` on the archive."""
    archive = tmp_path / "image.img.xz"
    with patch("subprocess.run", return_value=completed()) as mock_run:
        download.verify_xz(archive)
    mock_run.assert_called_once_with(
        ["xz", "-t", str(archive)],
        check=False,
        capture_output=False,
        text=True,
    )


def test_fetch_text_runs_curl_with_byte_capture() -> None:
    """Text fetching captures raw bytes and decodes them as UTF-8."""
    with patch("subprocess.run", return_value=completed_bytes(b"body")) as mock_run:
        result = download.fetch_text("https://example.test/data")
    assert result == "body"
    mock_run.assert_called_once_with(
        ["curl", "-fsSL", "https://example.test/data"],
        check=False,
        capture_output=True,
        text=False,
    )


def test_fetch_text_non_utf8_body_raises_download_text_error() -> None:
    """A non-UTF-8 response raises a clear error that names the URL."""
    url = "https://example.test/image.img.xz.sha"
    with patch("subprocess.run", return_value=completed_bytes(b"\xfd7zXZ\x00")) as mock_run:
        with pytest.raises(download.DownloadTextError, match=re.escape(url)) as excinfo:
            download.fetch_text(url)
    assert excinfo.value.url == url
    mock_run.assert_called_once_with(
        ["curl", "-fsSL", url],
        check=False,
        capture_output=True,
        text=False,
    )


def test_fetch_file_runs_curl_to_destination(tmp_path: Path) -> None:
    """File fetching writes the curl response to the destination."""
    destination = tmp_path / "image.img.xz"
    with patch("subprocess.run", return_value=completed()) as mock_run:
        result = download.fetch_file("https://example.test/image", destination)
    assert result == destination
    mock_run.assert_called_once_with(
        ["curl", "-fL", "-o", str(destination), "https://example.test/image"],
        check=False,
        capture_output=False,
        text=True,
    )


def test_sha_url_appends_sha_suffix() -> None:
    """The checksum URL is the image URL plus ``.sha``."""
    assert download.sha_url("https://example.test/image.img.xz") == (
        "https://example.test/image.img.xz.sha"
    )


def test_decompress_runs_xz_and_returns_uncompressed_path(tmp_path: Path) -> None:
    """Decompression keeps the archive and returns the ``.img`` path."""
    archive = tmp_path / "image.img.xz"
    with patch("subprocess.run", return_value=completed()) as mock_run:
        result = download.decompress(archive)
    assert result == tmp_path / "image.img"
    mock_run.assert_called_once_with(
        ["xz", "-dk", str(archive)],
        check=False,
        capture_output=False,
        text=True,
    )


@pytest.mark.parametrize(
    ("url", "expected"),
    [
        (download.PINNED_IMAGE_URL, PINNED_NAME),
        ("https://example.test/board/Resolute_current_minimal", "base.img.xz"),
        ("https://example.test/plain.img", "plain.img"),
    ],
)
def test_image_name_selects_download_name(url: str, expected: str) -> None:
    """The download name comes from the URL when it looks like an image."""
    assert download._image_name(url) == expected


def test_obtain_base_image_local_img_returns_path_and_digest(tmp_path: Path) -> None:
    """A local image is hashed and returned without a download."""
    image = tmp_path / "base.img"
    image.write_bytes(b"image")
    with patch("subprocess.run") as mock_run:
        result = download.obtain_base_image(image=image, image_url=None, work_dir=tmp_path)
    assert result == download.BaseImage(path=image, sha256=_sha(b"image"))
    mock_run.assert_not_called()


def test_obtain_base_image_local_xz_verifies_and_decompresses(tmp_path: Path) -> None:
    """A local archive is tested and decompressed."""
    image = tmp_path / "base.img.xz"
    image.write_bytes(b"image")
    with patch("subprocess.run", return_value=completed()) as mock_run:
        result = download.obtain_base_image(image=image, image_url=None, work_dir=tmp_path)
    assert result == download.BaseImage(path=tmp_path / "base.img", sha256=_sha(b"image"))
    assert mock_run.call_args_list == [
        call(["xz", "-t", str(image)], check=False, capture_output=False, text=True),
        call(["xz", "-dk", str(image)], check=False, capture_output=False, text=True),
    ]


def test_obtain_base_image_local_xz_dry_run_returns_uncompressed_path(
    tmp_path: Path,
) -> None:
    """Dry-run does not hash an existing local archive."""
    image = tmp_path / "base.img.xz"
    image.write_bytes(b"image")
    with patch("subprocess.run") as mock_run:
        result = download.obtain_base_image(
            image=image,
            image_url=None,
            work_dir=tmp_path,
            dry_run=True,
        )
    assert result == download.BaseImage(path=tmp_path / "base.img", sha256="")
    mock_run.assert_not_called()


def test_obtain_base_image_missing_local_image_raises(tmp_path: Path) -> None:
    """A missing local image raises a not-found error."""
    with pytest.raises(
        download.ImageNotFoundError,
        match=re.escape("Base image not found"),
    ):
        download.obtain_base_image(
            image=tmp_path / "missing.img",
            image_url=None,
            work_dir=tmp_path,
        )


def test_obtain_base_image_missing_local_image_dry_run_returns_path(tmp_path: Path) -> None:
    """Dry-run does not require the local image to exist."""
    image = tmp_path / "missing.img"
    result = download.obtain_base_image(
        image=image,
        image_url=None,
        work_dir=tmp_path,
        dry_run=True,
    )
    assert result == download.BaseImage(path=image, sha256="")


def test_obtain_base_image_url_downloads_verifies_and_decompresses(tmp_path: Path) -> None:
    """An explicit URL downloads, verifies, tests, and decompresses."""
    content = b"image"
    archive = tmp_path / PINNED_NAME
    archive.write_bytes(content)
    expected = _sha(content)
    outputs = [
        completed_bytes(f"{expected}  {PINNED_NAME}\n".encode()),
        completed(),
        completed(),
        completed(),
    ]
    with patch("subprocess.run", side_effect=outputs) as mock_run:
        result = download.obtain_base_image(
            image=None,
            image_url=download.PINNED_IMAGE_URL,
            work_dir=tmp_path,
        )
    assert result == download.BaseImage(
        path=archive.with_suffix(""),
        sha256=expected,
    )
    assert mock_run.call_args_list == [
        call(
            ["curl", "-fsSL", f"{download.PINNED_IMAGE_URL}.sha"],
            check=False,
            capture_output=True,
            text=False,
        ),
        call(
            ["curl", "-fL", "-o", str(archive), download.PINNED_IMAGE_URL],
            check=False,
            capture_output=False,
            text=True,
        ),
        call(["xz", "-t", str(archive)], check=False, capture_output=False, text=True),
        call(["xz", "-dk", str(archive)], check=False, capture_output=False, text=True),
    ]


def test_obtain_base_image_url_plain_img_skips_decompression(tmp_path: Path) -> None:
    """A plain ``.img`` download is verified and used without decompression."""
    url = "https://example.test/plain.img"
    archive = tmp_path / "plain.img"
    archive.write_bytes(b"image")
    expected = _sha(b"image")
    outputs = [completed_bytes(f"{expected}  plain.img\n".encode()), completed()]
    with patch("subprocess.run", side_effect=outputs) as mock_run:
        result = download.obtain_base_image(image=None, image_url=url, work_dir=tmp_path)
    assert result == download.BaseImage(path=archive, sha256=expected)
    assert mock_run.call_args_list == [
        call(
            ["curl", "-fsSL", f"{url}.sha"],
            check=False,
            capture_output=True,
            text=False,
        ),
        call(
            ["curl", "-fL", "-o", str(archive), url],
            check=False,
            capture_output=False,
            text=True,
        ),
    ]


def test_obtain_base_image_url_checksum_mismatch_raises(tmp_path: Path) -> None:
    """A downloaded file with the wrong digest raises a checksum error."""
    content = b"image"
    archive = tmp_path / PINNED_NAME
    archive.write_bytes(content)
    outputs = [completed_bytes(f"{DIGEST}  {PINNED_NAME}\n".encode()), completed()]
    with patch("subprocess.run", side_effect=outputs):
        with pytest.raises(download.ChecksumError, match=re.escape("SHA-256 mismatch")):
            download.obtain_base_image(
                image=None,
                image_url=download.PINNED_IMAGE_URL,
                work_dir=tmp_path,
            )


def test_obtain_base_image_url_without_digest_raises(tmp_path: Path) -> None:
    """A checksum file without a digest stops before the image download."""
    with patch("subprocess.run", return_value=completed_bytes(b"no digest")) as mock_run:
        with pytest.raises(download.ShaParseError, match=re.escape("No 64-character")):
            download.obtain_base_image(
                image=None,
                image_url=download.PINNED_IMAGE_URL,
                work_dir=tmp_path,
            )
    assert mock_run.call_args_list == [
        call(
            ["curl", "-fsSL", f"{download.PINNED_IMAGE_URL}.sha"],
            check=False,
            capture_output=True,
            text=False,
        ),
    ]


def test_obtain_base_image_url_dry_run_prints_commands(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints every download and decompression command."""
    with patch("subprocess.run") as mock_run:
        result = download.obtain_base_image(
            image=None,
            image_url=download.PINNED_IMAGE_URL,
            work_dir=tmp_path,
            dry_run=True,
        )
    output = capsys.readouterr().out
    assert result.path == tmp_path / PINNED_NAME.removesuffix(".xz")
    assert result.sha256 == ""
    assert f"+ curl -fsSL {download.PINNED_IMAGE_URL}.sha\n" in output
    assert f"+ xz -t {tmp_path / PINNED_NAME}\n" in output
    mock_run.assert_not_called()


def test_obtain_base_image_default_uses_shortlink_for_sha_and_image(
    tmp_path: Path,
) -> None:
    """The default path fetches the shortlink and its ``.sha`` companion."""
    content = b"image"
    archive = tmp_path / "base.img.xz"
    archive.write_bytes(content)
    expected = _sha(content)
    outputs = [
        completed_bytes(f"{expected}  base.img.xz\n".encode()),
        completed(),
        completed(),
        completed(),
    ]
    with patch("subprocess.run", side_effect=outputs) as mock_run:
        result = download.obtain_base_image(image=None, image_url=None, work_dir=tmp_path)
    assert result == download.BaseImage(path=tmp_path / "base.img", sha256=expected)
    assert mock_run.call_args_list == [
        call(
            ["curl", "-fsSL", f"{download.BASE_IMAGE_URL}.sha"],
            check=False,
            capture_output=True,
            text=False,
        ),
        call(
            ["curl", "-fL", "-o", str(archive), download.BASE_IMAGE_URL],
            check=False,
            capture_output=False,
            text=True,
        ),
        call(["xz", "-t", str(archive)], check=False, capture_output=False, text=True),
        call(["xz", "-dk", str(archive)], check=False, capture_output=False, text=True),
    ]


def test_obtain_base_image_default_dry_run_uses_base_url(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run uses the shortlink for the checksum and the image."""
    with patch("subprocess.run") as mock_run:
        result = download.obtain_base_image(
            image=None,
            image_url=None,
            work_dir=tmp_path,
            dry_run=True,
        )
    output = capsys.readouterr().out
    assert result.path == tmp_path / "base.img"
    assert f"+ curl -fsSL {download.BASE_IMAGE_URL}.sha\n" in output
    assert f"+ curl -fL -o {tmp_path / 'base.img.xz'} {download.BASE_IMAGE_URL}\n" in output
    assert "-fsSIL" not in output
    mock_run.assert_not_called()
