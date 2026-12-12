#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Run the external commands used to assemble an image.

Every external process in the builder goes through :func:`run`, so dry-run
mode has one place to print a command instead of executing it.
"""

from __future__ import annotations

import shlex
import subprocess
import sys
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Sequence


class CommandError(RuntimeError):
    """Raised when an external command exits with a non-zero status."""

    def __init__(self, argv: Sequence[str], returncode: int, stderr: str = "") -> None:
        """Record the command, its status, and any captured error output."""
        self.argv = tuple(argv)
        self.returncode = returncode
        message = f"Command failed ({returncode}): {shlex.join(self.argv)}"
        if stderr.strip():
            message = f"{message}: {stderr.strip()}"
        super().__init__(message)


def run(argv: Sequence[str], *, dry_run: bool = False, capture: bool = False) -> str:
    """Run an external command and return its standard output.

    Args:
        argv: Command and arguments to execute.
        dry_run: Print the command instead of running it.
        capture: Capture standard output and standard error.

    Returns:
        The captured standard output, or an empty string when output is not
        captured or the command runs in dry-run mode.

    Raises:
        CommandError: If the command exits with a non-zero status.

    """
    if dry_run:
        sys.stdout.write(f"+ {shlex.join(argv)}\n")
        return ""
    # The argv list is built inside this package; no shell or user string runs.
    completed = subprocess.run(  # noqa: S603
        argv,
        check=False,
        capture_output=capture,
        text=True,
    )
    if completed.returncode != 0:
        raise CommandError(argv, completed.returncode, completed.stderr or "")
    return completed.stdout or ""
