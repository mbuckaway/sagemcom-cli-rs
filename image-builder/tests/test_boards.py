#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Unit tests for the Orange Pi board whitelist."""

import re

import pytest

from orangepi_image import boards

ARMHF_BOARDS = (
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
)
ARM64_BOARDS = (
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
)


def test_boards_whitelist_has_42_boards() -> None:
    """The whitelist contains exactly the 42 Orange Pi ARM boards."""
    assert len(boards.WHITELISTED_BOARDS) == 42


def test_boards_armhf_set_matches_specification() -> None:
    """The armhf set matches the specified 13 boards."""
    assert boards.ARMHF_BOARDS == frozenset(ARMHF_BOARDS)


def test_boards_arm64_set_matches_specification() -> None:
    """The arm64 set matches the specified 29 boards."""
    assert boards.ARM64_BOARDS == frozenset(ARM64_BOARDS)


def test_boards_sets_are_disjoint() -> None:
    """No board is listed under both architectures."""
    assert boards.ARMHF_BOARDS.isdisjoint(boards.ARM64_BOARDS)


def test_boards_supported_set_contains_only_orangepizero() -> None:
    """Only the Orange Pi Zero is wired end-to-end."""
    assert boards.SUPPORTED_BOARDS == frozenset({"orangepizero"})


@pytest.mark.parametrize("board", ARMHF_BOARDS)
def test_arch_for_board_armhf_board_returns_armhf(board: str) -> None:
    """Every armhf board reports the armhf architecture."""
    assert boards.arch_for_board(board) == "armhf"


@pytest.mark.parametrize("board", ARM64_BOARDS)
def test_arch_for_board_arm64_board_returns_arm64(board: str) -> None:
    """Every arm64 board reports the arm64 architecture."""
    assert boards.arch_for_board(board) == "arm64"


@pytest.mark.parametrize("board", ["", "orangepir2s", "orangepirv2", "unknown", "ORANGEPIZERO"])
def test_arch_for_board_unlisted_board_raises_unsupported(board: str) -> None:
    """A board outside the whitelist raises the unknown-board error."""
    with pytest.raises(
        boards.UnsupportedBoardError,
        match=re.escape("Unknown Orange Pi board"),
    ):
        boards.arch_for_board(board)


@pytest.mark.parametrize("board", ["orangepizero2", "orangepipc", "orangepi5"])
def test_resolve_board_whitelisted_unsupported_board_raises(
    board: str,
) -> None:
    """A whitelisted board without a build path raises the distinct error."""
    with pytest.raises(
        boards.BoardNotSupportedError,
        match=re.escape("Board is not supported yet"),
    ):
        boards.resolve_board(board)


def test_resolve_board_supported_board_returns_armhf() -> None:
    """The Orange Pi Zero resolves to armhf."""
    assert boards.resolve_board("orangepizero") == "armhf"


@pytest.mark.parametrize("board", ["", "orangepir2s"])
def test_resolve_board_unlisted_board_raises_unsupported(board: str) -> None:
    """The supported-board resolver also rejects unknown boards."""
    with pytest.raises(
        boards.UnsupportedBoardError,
        match=re.escape("Unknown Orange Pi board"),
    ):
        boards.resolve_board(board)
