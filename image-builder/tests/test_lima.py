#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Unit tests for Lima VM discovery and selection."""

import json
import shlex
from pathlib import Path
from unittest.mock import call, patch

import pytest

from orangepi_image import lima
from tests.support import completed


def _jsonl(*vms: tuple[str, str]) -> str:
    """Return JSON Lines for the given name/status pairs."""
    lines = [json.dumps({"name": name, "status": status}) for name, status in vms]
    return "\n".join(lines) + "\n"


def _list_call() -> object:
    """Return the expected ``limactl list`` call."""
    return call(
        ["limactl", "list", "--json"],
        check=False,
        capture_output=True,
        text=True,
    )


def _probe_call(vm_name: str, work_dir: Path) -> object:
    """Return the expected writability-probe call."""
    probe = work_dir / ".lima-write-probe"
    script = f"touch {shlex.quote(str(probe))} && rm -f {shlex.quote(str(probe))}"
    return call(
        ["limactl", "shell", vm_name, "--", "sh", "-c", script],
        check=False,
        capture_output=True,
        text=True,
    )


def _create_call(name: str, work_dir: Path, template: str) -> object:
    """Return the expected ``limactl start`` call."""
    mount = f"{work_dir}:{work_dir}:w"
    return call(
        [
            "limactl",
            "start",
            "--name",
            name,
            "--cpus",
            "2",
            "--memory",
            "4",
            "--disk",
            "20",
            "--mount",
            mount,
            template,
        ],
        check=False,
        capture_output=False,
        text=True,
    )


def test_list_vms_multiple_lines_returns_vms() -> None:
    """Valid JSON Lines produce one Vm per object."""
    output = _jsonl(("first", "Running"), ("second", "Stopped"))
    with patch("subprocess.run", return_value=completed(output)) as mock_run:
        result = lima.list_vms()
    assert result == [
        lima.Vm(name="first", status="Running"),
        lima.Vm(name="second", status="Stopped"),
    ]
    mock_run.assert_called_once_with(
        ["limactl", "list", "--json"],
        check=False,
        capture_output=True,
        text=True,
    )


def test_list_vms_skips_blank_and_malformed_lines() -> None:
    """Blank lines and unusable objects are ignored."""
    output = (
        '{"name": "first", "status": "Running"}\n'
        "\n"
        "not json\n"
        "[]\n"
        '{"name": 1, "status": "Running"}\n'
        '{"name": "missing-status"}\n'
        '{"name": "second", "status": "Stopped", "arch": "aarch64"}\n'
        "   \n"
    )
    with patch("subprocess.run", return_value=completed(output)):
        result = lima.list_vms()
    assert result == [
        lima.Vm(name="first", status="Running"),
        lima.Vm(name="second", status="Stopped"),
    ]


@pytest.mark.parametrize("output", ["", "\n\n", "not json\n[]\n"])
def test_list_vms_unusable_output_returns_empty_list(output: str) -> None:
    """Output without a usable VM returns an empty list."""
    with patch("subprocess.run", return_value=completed(output)):
        assert lima.list_vms() == []


def test_list_vms_dry_run_prints_command_and_returns_empty(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the list command and reads no VM data."""
    with patch("subprocess.run") as mock_run:
        result = lima.list_vms(dry_run=True)
    assert result == []
    assert capsys.readouterr().out == "+ limactl list --json\n"
    mock_run.assert_not_called()


def test_is_writable_success_returns_true(tmp_path: Path) -> None:
    """A zero-status probe reports a writable path."""
    work = tmp_path / "work"
    with patch("subprocess.run", return_value=completed()) as mock_run:
        result = lima.is_writable("traillens-ci", work)
    assert result is True
    mock_run.assert_called_once_with(
        [
            "limactl",
            "shell",
            "traillens-ci",
            "--",
            "sh",
            "-c",
            (
                f"touch {shlex.quote(str(work / '.lima-write-probe'))} && "
                f"rm -f {shlex.quote(str(work / '.lima-write-probe'))}"
            ),
        ],
        check=False,
        capture_output=True,
        text=True,
    )


def test_is_writable_probe_failure_returns_false(tmp_path: Path) -> None:
    """A non-zero probe reports a non-writable path without raising."""
    with patch("subprocess.run", return_value=completed(returncode=1)):
        result = lima.is_writable("traillens-ci", tmp_path / "work")
    assert result is False


def test_is_writable_dry_run_prints_command_and_returns_true(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the probe and reports success."""
    work = tmp_path / "work"
    with patch("subprocess.run") as mock_run:
        result = lima.is_writable("traillens-ci", work, dry_run=True)
    assert result is True
    assert "+ limactl shell traillens-ci -- sh -c " in capsys.readouterr().out
    mock_run.assert_not_called()


def test_create_vm_returns_name_after_start(tmp_path: Path) -> None:
    """VM creation runs limactl start with the mount and template."""
    work = tmp_path / "work"
    with patch("subprocess.run", return_value=completed()) as mock_run:
        result = lima.create_vm("new-vm", work, "template:ubuntu-24.04")
    assert result == "new-vm"
    mock_run.assert_called_once_with(
        [
            "limactl",
            "start",
            "--name",
            "new-vm",
            "--cpus",
            "2",
            "--memory",
            "4",
            "--disk",
            "20",
            "--mount",
            f"{work}:{work}:w",
            "template:ubuntu-24.04",
        ],
        check=False,
        capture_output=False,
        text=True,
    )


def test_create_vm_dry_run_prints_command_and_returns_name(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the start command and returns the requested name."""
    work = tmp_path / "work"
    with patch("subprocess.run") as mock_run:
        result = lima.create_vm("new-vm", work, "template:ubuntu-24.04", dry_run=True)
    assert result == "new-vm"
    assert "+ limactl start --name new-vm --cpus 2 --memory 4 --disk 20" in (
        capsys.readouterr().out
    )
    mock_run.assert_not_called()


def test_select_vm_explicit_existing_name_returns_it(tmp_path: Path) -> None:
    """An explicit name that exists is used without probing or creating."""
    work = tmp_path / "work"
    output = _jsonl(("traillens-ci", "Running"))
    with patch("subprocess.run", side_effect=[completed(output)]) as mock_run:
        result = lima.select_vm("traillens-ci", work, template="template:ubuntu-24.04")
    assert result == "traillens-ci"
    assert mock_run.call_args_list == [_list_call()]
    assert work.is_dir()


def test_select_vm_explicit_missing_name_creates_it(tmp_path: Path) -> None:
    """An explicit name that is absent triggers VM creation."""
    work = tmp_path / "work"
    output = _jsonl(("other", "Running"))
    outputs = [completed(output), completed()]
    with patch("subprocess.run", side_effect=outputs) as mock_run:
        result = lima.select_vm("new-vm", work, template="template:ubuntu-24.04")
    assert result == "new-vm"
    assert mock_run.call_args_list == [
        _list_call(),
        _create_call("new-vm", work, "template:ubuntu-24.04"),
    ]


def test_select_vm_auto_prefers_running_writable_vm(tmp_path: Path) -> None:
    """Auto selection probes running VMs before stopped VMs."""
    work = tmp_path / "work"
    output = _jsonl(("stopped", "Stopped"), ("running", "Running"))
    outputs = [completed(output), completed()]
    with patch("subprocess.run", side_effect=outputs) as mock_run:
        result = lima.select_vm(None, work, template="template:ubuntu-24.04")
    assert result == "running"
    assert mock_run.call_args_list == [
        _list_call(),
        _probe_call("running", work),
    ]


def test_select_vm_auto_skips_non_writable_vm(tmp_path: Path) -> None:
    """Auto selection returns the first VM whose probe succeeds."""
    work = tmp_path / "work"
    output = _jsonl(("bad", "Running"), ("good", "Stopped"))
    outputs = [completed(output), completed(returncode=1), completed()]
    with patch("subprocess.run", side_effect=outputs) as mock_run:
        result = lima.select_vm("auto", work, template="template:ubuntu-24.04")
    assert result == "good"
    assert mock_run.call_args_list == [
        _list_call(),
        _probe_call("bad", work),
        _probe_call("good", work),
    ]


def test_select_vm_auto_without_vms_creates_default(tmp_path: Path) -> None:
    """Auto selection with no VMs creates the default VM."""
    work = tmp_path / "work"
    outputs = [completed(""), completed()]
    with patch("subprocess.run", side_effect=outputs) as mock_run:
        result = lima.select_vm("auto", work, template="template:ubuntu-24.04")
    assert result == "orangepi-build"
    assert mock_run.call_args_list == [
        _list_call(),
        _create_call("orangepi-build", work, "template:ubuntu-24.04"),
    ]


def test_select_vm_dry_run_prints_list_and_create_without_creating(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the list and create commands and creates nothing."""
    work = tmp_path / "work"
    with patch("subprocess.run") as mock_run:
        result = lima.select_vm("auto", work, template="template:ubuntu-24.04", dry_run=True)
    output = capsys.readouterr().out
    assert result == "orangepi-build"
    assert "+ limactl list --json\n" in output
    assert "+ limactl start --name orangepi-build" in output
    assert not work.exists()
    mock_run.assert_not_called()
