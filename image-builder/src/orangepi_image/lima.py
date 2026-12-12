#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Discover and create Lima VMs for the macOS mount backend.

The macOS backend needs a VM that can write to the builder work directory.
:func:`select_vm` reuses a usable VM when one exists and creates a VM only
when none can service the work directory.
"""

from __future__ import annotations

import json
import shlex
from dataclasses import dataclass
from typing import TYPE_CHECKING

from orangepi_image.shell import CommandError, run

if TYPE_CHECKING:
    from collections.abc import Sequence
    from pathlib import Path

_DEFAULT_CREATED_VM = "orangepi-build"
_PROBE_NAME = ".lima-write-probe"


@dataclass(frozen=True)
class Vm:
    """A Lima VM entry from ``limactl list --json``."""

    name: str
    status: str


def list_vms(*, dry_run: bool = False) -> list[Vm]:
    """Return the Lima VMs reported by ``limactl list --json``.

    Args:
        dry_run: Print the command instead of running it.

    Returns:
        Every line that parsed as a VM; blank and malformed lines are skipped.

    """
    output = run(["limactl", "list", "--json"], dry_run=dry_run, capture=True)
    vms: list[Vm] = []
    for line in output.splitlines():
        vm = _parse_vm(line)
        if vm is not None:
            vms.append(vm)
    return vms


def is_writable(vm_name: str, path: Path, *, dry_run: bool = False) -> bool:
    """Return whether a VM can write to a host path.

    Args:
        vm_name: Lima VM name.
        path: Directory to probe.
        dry_run: Print the command and report success instead of running it.

    Returns:
        ``True`` when the probe command exits with status 0.

    """
    probe = path / _PROBE_NAME
    script = f"touch {shlex.quote(str(probe))} && rm -f {shlex.quote(str(probe))}"
    try:
        run(
            ["limactl", "shell", vm_name, "--", "sh", "-c", script],
            dry_run=dry_run,
            capture=True,
        )
    except CommandError:
        return False
    return True


def create_vm(
    name: str,
    work_dir: Path,
    template: str,
    *,
    dry_run: bool = False,
) -> str:
    """Create a Lima VM with a writable mount of the work directory.

    Args:
        name: New VM name.
        work_dir: Directory to mount read-write at the same host path.
        template: Lima template name.
        dry_run: Print the command instead of running it.

    Returns:
        The new VM name.

    """
    mount = f"{work_dir}:{work_dir}:w"
    run(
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
        dry_run=dry_run,
    )
    return name


def select_vm(
    vm_name: str | None,
    work_dir: Path,
    *,
    template: str,
    dry_run: bool = False,
) -> str:
    """Return a VM that can write to the work directory.

    Args:
        vm_name: Explicit VM name, ``None``, or ``auto``.
        work_dir: Directory that must be writable in the VM.
        template: Lima template used when a VM must be created.
        dry_run: Print the commands instead of running them.

    Returns:
        The name of a usable existing VM, or the newly created VM name.

    """
    resolved = work_dir.resolve()
    _ensure_work_dir(resolved, dry_run=dry_run)
    vms = list_vms(dry_run=dry_run)
    if vm_name is not None and vm_name != "auto":
        if any(vm.name == vm_name for vm in vms):
            return vm_name
        return create_vm(vm_name, resolved, template, dry_run=dry_run)
    for vm in _running_first(vms):
        if is_writable(vm.name, resolved, dry_run=dry_run):
            return vm.name
    return create_vm(_DEFAULT_CREATED_VM, resolved, template, dry_run=dry_run)


def _ensure_work_dir(work_dir: Path, *, dry_run: bool) -> None:
    """Create the work directory on the host."""
    if not dry_run:
        work_dir.mkdir(parents=True, exist_ok=True)


def _running_first(vms: Sequence[Vm]) -> list[Vm]:
    """Return running VMs before all other VMs."""
    running = [vm for vm in vms if vm.status == "Running"]
    other = [vm for vm in vms if vm.status != "Running"]
    return running + other


def _parse_vm(line: str) -> Vm | None:
    """Parse one JSONL line, skipping blank and malformed lines."""
    if not line.strip():
        return None
    try:
        payload: object = json.loads(line)
    except json.JSONDecodeError:
        return None
    if not isinstance(payload, dict):
        return None
    name = payload.get("name")
    status = payload.get("status")
    if not isinstance(name, str) or not isinstance(status, str):
        return None
    return Vm(name=name, status=status)
