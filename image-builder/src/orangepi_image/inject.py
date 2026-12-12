#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Mount the image, write the payload and configuration, then unmount.

Linux mounts the image with ``losetup`` and ``mount`` on the host. macOS
runs the same commands inside a Lima VM, because the host cannot mount ext4.
Both backends expose the root partition as one writable directory.
"""

from __future__ import annotations

import shlex
import shutil
import sys
from contextlib import contextmanager
from dataclasses import dataclass
from typing import TYPE_CHECKING

from orangepi_image.shell import run
from orangepi_image.templates import render

if TYPE_CHECKING:
    from collections.abc import Iterator
    from pathlib import Path

DEFAULT_VM_NAME = "orangepi-build"

HOSTS_TEMPLATE = "127.0.1.1 @@HOSTNAME@@.local @@HOSTNAME@@\n"
STATIC_NETPLAN = """\
network:
  version: 2
  ethernets:
    eth0:
      addresses: [@@ADDRESS@@]
      routes:
        - to: default
          via: @@GATEWAY@@
      nameservers:
        addresses: [@@DNS@@]
"""
DHCP_NETPLAN = """\
network:
  version: 2
  ethernets:
    eth0:
      dhcp4: true
"""
AVAHI_TEMPLATE = """\
[server]
host-name=@@HOSTNAME@@
domain-name=local
"""
LOGIN_TEMPLATE = """\
PRESET_ROOT_PASSWORD="@@ROOT_PASSWORD@@"
PRESET_ROOT_SSH_KEY="@@ROOT_KEY@@"
PRESET_USER_NAME="@@USER@@"
PRESET_USER_PASSWORD="@@USER_PASSWORD@@"
PRESET_USER_SSH_KEY="@@USER_KEY@@"
PRESET_DEFAULT_REALNAME="@@USER@@"
"""
PROVISIONING_SCRIPT = """\
#!/bin/sh
set -eu
for deb in /root/payload/*.deb; do
    [ -e "$deb" ] || continue
    dpkg -i "$deb"
done
if [ -f /root/payload/AdGuardHome ]; then
    install -m 0755 /root/payload/AdGuardHome /usr/local/bin/AdGuardHome
fi
"""
PROVISION_SERVICE = """\
[Unit]
Description=Orange Pi provisioning
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=/root/provisioning.sh
RemainAfterExit=yes

[Install]
WantedBy=multi-user.target
"""


class MountError(RuntimeError):
    """Raised when the image cannot be mounted or unmounted."""


class UnsupportedPlatformError(MountError):
    """Raised when the host platform has no mount backend."""

    def __init__(self, platform: str) -> None:
        """Record the unsupported platform name."""
        self.platform = platform
        super().__init__(f"Unsupported host platform: {platform}")


@dataclass(frozen=True)
class NetworkConfig:
    """Network settings for the image."""

    address: str | None
    gateway: str
    dns: tuple[str, ...]


@dataclass(frozen=True)
class Credentials:
    """Login credentials for the root and user accounts."""

    user: str
    password: str | None = None
    ssh_key: str | None = None
    root_password: str | None = None
    root_key: str | None = None


@dataclass(frozen=True)
class Injection:
    """Everything the injection step writes into the image."""

    hostname: str
    network: NetworkConfig
    credentials: Credentials
    sagemcom_deb: Path | None = None
    adguard_binary: Path | None = None
    upstream_dns: tuple[str, ...] = ()


@contextmanager
def mounted_image(
    image: Path,
    mountpoint: Path,
    *,
    vm_name: str = DEFAULT_VM_NAME,
    dry_run: bool = False,
) -> Iterator[Path]:
    """Mount the image root partition and yield the mount point.

    Args:
        image: Decompressed image file.
        mountpoint: Directory that receives the root partition.
        vm_name: Lima VM name used on macOS.
        dry_run: Print the commands instead of running them.

    Yields:
        The mount point.

    Raises:
        UnsupportedPlatformError: If the host platform is not Linux or macOS.

    """
    match sys.platform:
        case "linux":
            with _linux_mount(image, mountpoint, dry_run=dry_run) as root:
                yield root
        case "darwin":
            with _lima_mount(image, mountpoint, vm_name=vm_name, dry_run=dry_run) as root:
                yield root
        case other:
            raise UnsupportedPlatformError(other)


def install_payload(
    image: Path,
    plan: Injection,
    *,
    work_dir: Path,
    vm_name: str = DEFAULT_VM_NAME,
    dry_run: bool = False,
) -> None:
    """Mount the image, inject the payload, and unmount it.

    Args:
        image: Decompressed image file.
        plan: Files and settings to write.
        work_dir: Directory that holds the mount point.
        vm_name: Lima VM name used on macOS.
        dry_run: Print the commands instead of running them.

    """
    mountpoint = (work_dir / "mnt").resolve()
    with mounted_image(
        image.resolve(),
        mountpoint,
        vm_name=vm_name,
        dry_run=dry_run,
    ):
        inject(mountpoint, plan, dry_run=dry_run)


def inject(root: Path, plan: Injection, *, dry_run: bool = False) -> None:
    """Write configuration files and payload files into the root filesystem.

    Args:
        root: Mounted root filesystem.
        plan: Files and settings to write.
        dry_run: Print the writes instead of performing them.

    """
    _write_text(root, "etc/hostname", f"{plan.hostname}\n", dry_run=dry_run)
    _write_text(
        root,
        "etc/hosts",
        render(HOSTS_TEMPLATE, {"HOSTNAME": plan.hostname}),
        dry_run=dry_run,
    )
    _write_network(root, plan.network, dry_run=dry_run)
    _write_text(
        root,
        "etc/avahi/avahi-daemon.conf",
        render(AVAHI_TEMPLATE, {"HOSTNAME": plan.hostname}),
        dry_run=dry_run,
    )
    _write_text(
        root,
        "root/.not_logged_in_yet",
        render(LOGIN_TEMPLATE, _credential_values(plan.credentials)),
        dry_run=dry_run,
    )
    _write_text(
        root,
        "root/provisioning.sh",
        PROVISIONING_SCRIPT,
        mode=0o755,
        dry_run=dry_run,
    )
    _write_text(
        root,
        "etc/systemd/system/orangepi-provision.service",
        PROVISION_SERVICE,
        dry_run=dry_run,
    )
    _write_payload(root, plan, dry_run=dry_run)


@contextmanager
def _linux_mount(
    image: Path,
    mountpoint: Path,
    *,
    dry_run: bool = False,
) -> Iterator[Path]:
    """Mount the image with host tools and yield the mount point."""
    _prepare_mountpoint(mountpoint, dry_run=dry_run)
    loop = (
        run(
            ["losetup", "-Pf", "--show", str(image)],
            dry_run=dry_run,
            capture=True,
        ).strip()
        or "<loop>"
    )
    mounted = False
    try:
        run(["partprobe", loop], dry_run=dry_run)
        run(["mount", f"{loop}p1", str(mountpoint)], dry_run=dry_run)
        mounted = True
        yield mountpoint
    finally:
        try:
            if mounted:
                run(["umount", "-R", str(mountpoint)], dry_run=dry_run)
        finally:
            run(["losetup", "-d", loop], dry_run=dry_run)


@contextmanager
def _lima_mount(
    image: Path,
    mountpoint: Path,
    *,
    vm_name: str = DEFAULT_VM_NAME,
    dry_run: bool = False,
) -> Iterator[Path]:
    """Mount the image inside a Lima VM and yield the mount point."""
    _prepare_mountpoint(mountpoint, dry_run=dry_run)
    script = " && ".join(
        (
            f"loop=$(losetup -Pf --show {shlex.quote(str(image))})",
            'partprobe "$loop"',
            'printf "%s" "$loop"',
        ),
    )
    loop = _lima(vm_name, script, dry_run=dry_run).strip() or "<loop>"
    mounted = False
    try:
        _lima(
            vm_name,
            shlex.join(["mount", f"{loop}p1", str(mountpoint)]),
            dry_run=dry_run,
        )
        mounted = True
        yield mountpoint
    finally:
        try:
            if mounted:
                _lima(
                    vm_name,
                    shlex.join(["umount", "-R", str(mountpoint)]),
                    dry_run=dry_run,
                )
        finally:
            _lima(vm_name, shlex.join(["losetup", "-d", loop]), dry_run=dry_run)


def _lima(vm_name: str, script: str, *, dry_run: bool = False) -> str:
    """Run a shell script inside a Lima VM."""
    return run(
        ["limactl", "shell", vm_name, "--", "sudo", "bash", "-c", script],
        dry_run=dry_run,
        capture=True,
    )


def _prepare_mountpoint(mountpoint: Path, *, dry_run: bool) -> None:
    """Create the mount point directory."""
    if not dry_run:
        mountpoint.mkdir(parents=True, exist_ok=True)


def _write_network(root: Path, network: NetworkConfig, *, dry_run: bool) -> None:
    """Write the netplan file and remove the Armbian DHCP default."""
    _remove(root / "etc/netplan/10-dhcp-all-interfaces.yaml", dry_run=dry_run)
    if network.address is None:
        _write_text(root, "etc/netplan/30-ethernets-dhcp.yaml", DHCP_NETPLAN, dry_run=dry_run)
        return
    content = render(
        STATIC_NETPLAN,
        {
            "ADDRESS": network.address,
            "GATEWAY": network.gateway,
            "DNS": ", ".join(network.dns),
        },
    )
    _write_text(root, "etc/netplan/30-ethernets-static.yaml", content, dry_run=dry_run)


def _credential_values(credentials: Credentials) -> dict[str, str]:
    """Return the template values for the first-login file."""
    return {
        "ROOT_PASSWORD": credentials.root_password or "",
        "ROOT_KEY": credentials.root_key or "",
        "USER": credentials.user,
        "USER_PASSWORD": credentials.password or "",
        "USER_KEY": credentials.ssh_key or "",
    }


def _write_payload(root: Path, plan: Injection, *, dry_run: bool) -> None:
    """Copy the payload artifacts into the image."""
    payload = root / "root" / "payload"
    if plan.sagemcom_deb is not None:
        _copy(plan.sagemcom_deb, payload / plan.sagemcom_deb.name, 0o644, dry_run=dry_run)
    if plan.adguard_binary is not None:
        _copy(plan.adguard_binary, payload / "AdGuardHome", 0o755, dry_run=dry_run)
        if plan.upstream_dns:
            _write_text(
                root,
                "etc/adguard-upstream-dns",
                "\n".join(plan.upstream_dns) + "\n",
                dry_run=dry_run,
            )


def _write_text(
    root: Path,
    relative: str,
    content: str,
    *,
    mode: int = 0o644,
    dry_run: bool = False,
) -> None:
    """Write a text file under the root filesystem."""
    target = root / relative
    if dry_run:
        sys.stdout.write(f"+ write {target}\n")
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(content)
    target.chmod(mode)


def _copy(source: Path, target: Path, mode: int, *, dry_run: bool) -> None:
    """Copy a payload file into the root filesystem."""
    if dry_run:
        sys.stdout.write(f"+ copy {source} {target}\n")
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)
    target.chmod(mode)


def _remove(target: Path, *, dry_run: bool) -> None:
    """Remove a file from the root filesystem if it exists."""
    if dry_run:
        sys.stdout.write(f"+ remove {target}\n")
        return
    target.unlink(missing_ok=True)
