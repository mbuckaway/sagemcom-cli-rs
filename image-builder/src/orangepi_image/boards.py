#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Orange Pi board whitelist and architecture map.

Only boards whose image path is wired end-to-end may be used to build an
image. The whitelist lists every board that Armbian supports for the Orange
Pi family; the supported set lists the boards this tool can build today.
"""

from __future__ import annotations

ARMHF_BOARDS = frozenset(
    {
        "orangepizero",
        "orangepipc",
        "orangepipcplus",
        "orangepione",
        "orangepilite",
        "orangepiplus",
        "orangepiplus2e",
        "orangepi2",
        "orangepi-r1",
        "orangepizeroplus2-h3",
        "orangepia31s",
        "orangepi",
        "orangepimini",
    },
)

ARM64_BOARDS = frozenset(
    {
        "orangepizero2",
        "orangepizero2w",
        "orangepizero3",
        "orangepizeroplus",
        "orangepipc2",
        "orangepiprime",
        "orangepizeroplus2-h5",
        "orangepiwin",
        "orangepioneplus",
        "orangepilite2",
        "orangepi3",
        "orangepi3-lts",
        "orangepi-4a",
        "orangepizero3w",
        "orangepi4pro",
        "orangepizero4",
        "orangepi-r1plus",
        "orangepi-r1plus-lts",
        "orangepi-rk3399",
        "orangepi4",
        "orangepi4-lts",
        "orangepi3b",
        "orangepi5",
        "orangepi5-plus",
        "orangepi5-max",
        "orangepi5-ultra",
        "orangepi5b",
        "orangepi5pro",
        "orangepi-cm5",
    },
)

WHITELISTED_BOARDS = ARMHF_BOARDS | ARM64_BOARDS
SUPPORTED_BOARDS = frozenset({"orangepizero"})

_ARCH_BY_BOARD: dict[str, str] = {
    **dict.fromkeys(ARMHF_BOARDS, "armhf"),
    **dict.fromkeys(ARM64_BOARDS, "arm64"),
}


class UnsupportedBoardError(RuntimeError):
    """Raised when a board is not in the Orange Pi whitelist."""

    def __init__(self, board: str) -> None:
        """Record the rejected board name."""
        self.board = board
        super().__init__(f"Unknown Orange Pi board: {board}")


class BoardNotSupportedError(RuntimeError):
    """Raised when a whitelisted board has no build path yet."""

    def __init__(self, board: str) -> None:
        """Record the not-yet-supported board name."""
        self.board = board
        super().__init__(f"Board is not supported yet: {board}")


def arch_for_board(name: str) -> str:
    """Return the CPU architecture for a whitelisted board.

    Args:
        name: Board name, for example ``orangepizero``.

    Returns:
        ``armhf`` or ``arm64``.

    Raises:
        UnsupportedBoardError: If the board is not in the whitelist.

    """
    try:
        return _ARCH_BY_BOARD[name]
    except KeyError:
        raise UnsupportedBoardError(name) from None


def resolve_board(name: str) -> str:
    """Return the architecture for a board this tool can build.

    Args:
        name: Board name, for example ``orangepizero``.

    Returns:
        ``armhf`` or ``arm64``.

    Raises:
        UnsupportedBoardError: If the board is not in the whitelist.
        BoardNotSupportedError: If the board is whitelisted but unsupported.

    """
    arch = arch_for_board(name)
    if name not in SUPPORTED_BOARDS:
        raise BoardNotSupportedError(name)
    return arch
