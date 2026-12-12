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
from pathlib import Path
from typing import TYPE_CHECKING

from orangepi_image.shell import run
from orangepi_image.templates import render

if TYPE_CHECKING:
    from collections.abc import Iterator, Sequence

DEFAULT_VM_NAME = "orangepi-build"
CONFIG_DIR = Path(__file__).resolve().parents[2] / "config"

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
PROVISION_SERVICE = """\
[Unit]
Description=Orange Pi provisioning
After=network-online.target armbian-resize-filesystem.service
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=/root/provisioning.sh

[Install]
WantedBy=multi-user.target
"""
ADGUARD_CONFIG = """\
schema_version: 35
http:
  address: @@HTTP_ADDRESS@@
dns:
  bind_hosts:
    - @@BIND_HOST@@
  port: 53
  upstream_dns:
@@UPSTREAM_DNS@@
filtering:
  protection_enabled: true
  filtering_enabled: true
filters:
  - enabled: true
    url: https://adguardteam.github.io/HostlistsRegistry/assets/filter_1.txt
    name: AdGuard DNS filter
    id: 1
users: []
"""
ADGUARD_SERVICE = """\
[Unit]
Description=AdGuard Home
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
WorkingDirectory=/opt/AdGuardHome
ExecStart=/opt/AdGuardHome/AdGuardHome -c /opt/AdGuardHome/AdGuardHome.yaml
Restart=always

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
    modem_host: str = "192.168.2.1"
    sagemcom_password: str = ""


@dataclass(frozen=True)
class _WriteText:
    """Write text content to a file inside the mounted root."""

    target: Path
    content: str
    mode: int = 0o644


@dataclass(frozen=True)
class _CopyFile:
    """Copy a host file into the mounted root."""

    source: Path
    target: Path
    mode: int


@dataclass(frozen=True)
class _RemoveFile:
    """Remove a file inside the mounted root."""

    target: Path


type _Operation = _WriteText | _CopyFile | _RemoveFile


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
        inject(mountpoint, plan, vm_name=vm_name, dry_run=dry_run)


def inject(
    root: Path,
    plan: Injection,
    *,
    config_dir: Path | None = None,
    vm_name: str = DEFAULT_VM_NAME,
    dry_run: bool = False,
) -> None:
    """Write configuration files and payload files into the root filesystem.

    Args:
        root: Mounted root filesystem.
        plan: Files and settings to write.
        config_dir: Directory with the provisioning template. Defaults to
            :data:`CONFIG_DIR`.
        vm_name: Lima VM name used on macOS.
        dry_run: Print the operations instead of performing them.

    """
    root = root.resolve()
    template_dir = CONFIG_DIR if config_dir is None else config_dir
    provisioning = render(
        (template_dir / "provisioning.sh").read_text(),
        {
            "MODEM_HOST": plan.modem_host,
            "SAGEMCOM_PASSWORD": plan.sagemcom_password,
        },
    )
    operations: list[_Operation] = [
        _WriteText(root / "etc/hostname", f"{plan.hostname}\n"),
        _WriteText(
            root / "etc/hosts",
            render(HOSTS_TEMPLATE, {"HOSTNAME": plan.hostname}),
        ),
    ]
    _network_operations(operations, root, plan.network)
    operations.extend(
        (
            _WriteText(
                root / "etc/avahi/avahi-daemon.conf",
                render(AVAHI_TEMPLATE, {"HOSTNAME": plan.hostname}),
            ),
            _WriteText(
                root / "root/.not_logged_in_yet",
                render(LOGIN_TEMPLATE, _credential_values(plan.credentials)),
            ),
            _WriteText(
                root / "root/provisioning.sh",
                provisioning,
                mode=0o755,
            ),
            _WriteText(
                root / "etc/systemd/system/orangepi-provision.service",
                PROVISION_SERVICE,
            ),
        )
    )
    _payload_operations(operations, root, plan)
    _dispatch(operations, vm_name=vm_name, dry_run=dry_run)


def _dispatch(
    operations: Sequence[_Operation],
    *,
    vm_name: str,
    dry_run: bool,
) -> None:
    """Apply operations on the host or inside the Lima VM."""
    match sys.platform:
        case "linux":
            _apply_direct(operations, dry_run=dry_run)
        case "darwin":
            _apply_lima(operations, vm_name=vm_name, dry_run=dry_run)
        case other:
            raise UnsupportedPlatformError(other)


def _apply_direct(operations: Sequence[_Operation], *, dry_run: bool) -> None:
    """Apply operations directly on the host filesystem."""
    for operation in operations:
        if isinstance(operation, _WriteText):
            if dry_run:
                sys.stdout.write(f"+ write {operation.target}\n")
                continue
            operation.target.parent.mkdir(parents=True, exist_ok=True)
            operation.target.write_text(operation.content)
            operation.target.chmod(operation.mode)
        elif isinstance(operation, _CopyFile):
            if dry_run:
                sys.stdout.write(f"+ copy {operation.source} {operation.target}\n")
                continue
            operation.target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(operation.source, operation.target)
            operation.target.chmod(operation.mode)
        elif dry_run:
            sys.stdout.write(f"+ remove {operation.target}\n")
        else:
            operation.target.unlink(missing_ok=True)


def _apply_lima(
    operations: Sequence[_Operation],
    *,
    vm_name: str,
    dry_run: bool,
) -> None:
    """Apply operations inside the Lima VM."""
    run(
        ["limactl", "shell", vm_name, "--", "sudo", "bash", "-s"],
        input_text=_render_remote_script(operations),
        capture=True,
        dry_run=dry_run,
    )


def _render_remote_script(operations: Sequence[_Operation]) -> str:
    """Render operations as one shell script for the Lima VM."""
    body = "\n".join(_remote_block(operation) for operation in operations)
    return f"set -eu\n{body}\n"


def _remote_block(operation: _Operation) -> str:
    """Render one operation as shell commands."""
    if isinstance(operation, _WriteText):
        delimiter = _heredoc_delimiter(operation.content)
        body = (
            operation.content
            if operation.content.endswith("\n") or not operation.content
            else f"{operation.content}\n"
        )
        quoted_target = shlex.quote(str(operation.target))
        return (
            f"mkdir -p {shlex.quote(str(operation.target.parent))}\n"
            f"cat > {quoted_target} <<'{delimiter}'\n"
            f"{body}{delimiter}\n"
            f"chmod {operation.mode:o} {quoted_target}"
        )
    if isinstance(operation, _CopyFile):
        return (
            f"install -D -m {operation.mode:o} "
            f"{shlex.quote(str(operation.source))} "
            f"{shlex.quote(str(operation.target))}"
        )
    return f"rm -f {shlex.quote(str(operation.target))}"


def _heredoc_delimiter(content: str) -> str:
    """Return a heredoc delimiter that does not occur as a content line."""
    delimiter = "EOF"
    lines = set(content.splitlines())
    while delimiter in lines:
        delimiter += "_"
    return delimiter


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


def _network_operations(
    operations: list[_Operation],
    root: Path,
    network: NetworkConfig,
) -> None:
    """Append the netplan operations."""
    operations.append(_RemoveFile(root / "etc/netplan/10-dhcp-all-interfaces.yaml"))
    if network.address is None:
        operations.append(_WriteText(root / "etc/netplan/30-ethernets-dhcp.yaml", DHCP_NETPLAN))
        return
    content = render(
        STATIC_NETPLAN,
        {
            "ADDRESS": network.address,
            "GATEWAY": network.gateway,
            "DNS": ", ".join(network.dns),
        },
    )
    operations.append(_WriteText(root / "etc/netplan/30-ethernets-static.yaml", content))


def _credential_values(credentials: Credentials) -> dict[str, str]:
    """Return the template values for the first-login file."""
    return {
        "ROOT_PASSWORD": credentials.root_password or "",
        "ROOT_KEY": credentials.root_key or "",
        "USER": credentials.user,
        "USER_PASSWORD": credentials.password or "",
        "USER_KEY": credentials.ssh_key or "",
    }


def _payload_operations(
    operations: list[_Operation],
    root: Path,
    plan: Injection,
) -> None:
    """Append the sagemcom and AdGuard operations."""
    if plan.sagemcom_deb is not None:
        operations.append(
            _CopyFile(
                plan.sagemcom_deb.resolve(),
                root / "root" / "payload" / plan.sagemcom_deb.name,
                0o644,
            )
        )
    if plan.adguard_binary is not None:
        _adguard_operations(operations, root, plan, plan.adguard_binary.resolve())


def _adguard_operations(
    operations: list[_Operation],
    root: Path,
    plan: Injection,
    binary: Path,
) -> None:
    """Append the AdGuard binary, config, and service operations."""
    operations.append(_CopyFile(binary, root / "opt/AdGuardHome/AdGuardHome", 0o755))
    host = _adguard_host(plan.network)
    operations.append(
        _WriteText(
            root / "opt/AdGuardHome/AdGuardHome.yaml",
            render(
                ADGUARD_CONFIG,
                {
                    "HTTP_ADDRESS": f"{host}:80",
                    "BIND_HOST": host,
                    "UPSTREAM_DNS": _upstream_dns_block(plan.upstream_dns),
                },
            ),
        )
    )
    operations.append(
        _WriteText(
            root / "etc/systemd/system/AdGuardHome.service",
            ADGUARD_SERVICE,
        )
    )


def _adguard_host(network: NetworkConfig) -> str:
    """Return the address AdGuard Home listens on."""
    if network.address is None:
        return "0.0.0.0"  # noqa: S104 - DHCP must listen on every interface
    return network.address.split("/", maxsplit=1)[0]


def _upstream_dns_block(upstream_dns: tuple[str, ...]) -> str:
    """Render upstream DNS URLs as YAML list items."""
    return "\n".join(f"    - {url}" for url in upstream_dns)
