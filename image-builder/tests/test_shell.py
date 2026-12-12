#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Unit tests for the external command runner."""

import re
from unittest.mock import patch

import pytest

from orangepi_image import shell
from tests.support import completed, completed_bytes


def test_run_captured_command_returns_stdout() -> None:
    """A captured command returns its standard output."""
    with patch("subprocess.run", return_value=completed("out")) as mock_run:
        result = shell.run(["echo", "hi"], capture=True)
    assert result == "out"
    mock_run.assert_called_once_with(
        ["echo", "hi"],
        check=False,
        capture_output=True,
        text=True,
    )


def test_run_uncaptured_command_returns_empty_string() -> None:
    """A command without capture returns an empty string."""
    with patch("subprocess.run", return_value=completed()) as mock_run:
        result = shell.run(["true"])
    assert result == ""
    mock_run.assert_called_once_with(
        ["true"],
        check=False,
        capture_output=False,
        text=True,
    )


def test_run_failed_command_raises_command_error_with_stderr() -> None:
    """A failed command raises an error that includes its status and stderr."""
    with patch("subprocess.run", return_value=completed(returncode=2, stderr="boom")):
        with pytest.raises(
            shell.CommandError,
            match=re.escape("Command failed (2): echo hi: boom"),
        ):
            shell.run(["echo", "hi"])


def test_run_failed_command_without_stderr_raises_command_error() -> None:
    """A failed command without stderr still reports its status."""
    with patch("subprocess.run", return_value=completed(returncode=3)):
        with pytest.raises(
            shell.CommandError,
            match=re.escape("Command failed (3): false"),
        ):
            shell.run(["false"])


def test_run_dry_run_prints_command_without_executing(capsys: pytest.CaptureFixture[str]) -> None:
    """Dry-run prints the shell-quoted command and skips execution."""
    with patch("subprocess.run") as mock_run:
        result = shell.run(["bash", "-c", "echo hi"], dry_run=True)
    assert result == ""
    assert capsys.readouterr().out == "+ bash -c 'echo hi'\n"
    mock_run.assert_not_called()


def test_run_with_input_passes_text_stdin() -> None:
    """A command with input receives the text on standard input."""
    with patch("subprocess.run", return_value=completed()) as mock_run:
        result = shell.run(["bash", "-s"], input_text="echo hi\n")
    assert result == ""
    mock_run.assert_called_once_with(
        ["bash", "-s"],
        check=False,
        capture_output=False,
        text=True,
        input="echo hi\n",
    )


def test_run_dry_run_with_input_prints_command_and_script(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the invocation followed by the script text."""
    with patch("subprocess.run") as mock_run:
        result = shell.run(["bash", "-s"], dry_run=True, input_text="echo hi\n")
    assert result == ""
    assert capsys.readouterr().out == "+ bash -s\necho hi\n"
    mock_run.assert_not_called()


def test_run_dry_run_with_input_without_newline_adds_one(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run terminates unterminated script text with a newline."""
    with patch("subprocess.run") as mock_run:
        shell.run(["bash", "-s"], dry_run=True, input_text="echo hi")
    assert capsys.readouterr().out == "+ bash -s\necho hi\n"
    mock_run.assert_not_called()


def test_run_bytes_captured_command_returns_stdout_bytes() -> None:
    """A byte-captured command returns its raw standard output."""
    with patch("subprocess.run", return_value=completed_bytes(b"out")) as mock_run:
        result = shell.run_bytes(["echo", "hi"])
    assert result == b"out"
    mock_run.assert_called_once_with(
        ["echo", "hi"],
        check=False,
        capture_output=True,
        text=False,
    )


def test_run_bytes_failed_command_raises_command_error() -> None:
    """A failed byte command raises an error with decoded stderr."""
    with patch(
        "subprocess.run",
        return_value=completed_bytes(returncode=2, stderr=b"boom"),
    ):
        with pytest.raises(
            shell.CommandError,
            match=re.escape("Command failed (2): echo hi: boom"),
        ):
            shell.run_bytes(["echo", "hi"])


def test_run_bytes_dry_run_prints_command_without_executing(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the command and returns empty bytes."""
    with patch("subprocess.run") as mock_run:
        result = shell.run_bytes(["echo", "hi"], dry_run=True)
    assert result == b""
    assert capsys.readouterr().out == "+ echo hi\n"
    mock_run.assert_not_called()
