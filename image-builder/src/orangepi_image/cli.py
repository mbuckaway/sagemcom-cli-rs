#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Build a customized Armbian image for an Orange Pi board.

The flow is: download the base image, download the payload artifacts, mount
the image, write the payload and configuration, unmount, and emit the final
``.img``. No cross-compilation, chroot, or QEMU is used.
"""

from __future__ import annotations

import argparse
import logging
import shutil
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, cast

from orangepi_image import artifacts, boards, download, inject, lima
from orangepi_image.shell import CommandError, run
from orangepi_image.templates import TemplateError

if TYPE_CHECKING:
    from collections.abc import Collection, Sequence

DEFAULT_IP = "192.168.2.9/24"
DEFAULT_GATEWAY = "192.168.2.1"
DEFAULT_DNS = "192.168.2.1,1.1.1.1"
DEFAULT_UPSTREAM_DNS = "https://dns.adguard-dns.com/dns-query,https://dns.quad9.net/dns-query"
DEFAULT_USER = "mark"
DEFAULT_BOARD = "orangepizero"
DEFAULT_HOSTNAME = "adguard"
DEFAULT_MODEM_HOST = "192.168.2.1"
DEFAULT_SAGEMCOM_PASSWORD = ""
DEFAULT_VM_NAME = "auto"
DEFAULT_VM_TEMPLATE = "template:ubuntu-24.04"
_CONFIG_KEYS = frozenset(
    {
        "ip",
        "dhcp",
        "gateway",
        "dns",
        "skip_adguard",
        "skip_sagemcom",
        "user",
        "password",
        "ssh_key",
        "root_password",
        "root_key",
        "flash",
        "board",
        "hostname",
        "image_url",
        "image",
        "sagemcom_version",
        "adguard_version",
        "upstream_dns",
        "output",
        "work_dir",
        "dry_run",
        "verbose",
        "keep_work",
        "vm_name",
        "vm_template",
        "modem_host",
        "sagemcom_password",
    },
)
_CSV_KEYS = frozenset({"dns", "upstream_dns"})
_LOGGER = logging.getLogger(__name__)


class ConfigError(RuntimeError):
    """Raised when the TOML configuration cannot be used."""


class ConfigReadError(ConfigError):
    """Raised when the TOML configuration cannot be read."""

    def __init__(self, path: Path) -> None:
        """Record the configuration path."""
        self.path = path
        super().__init__(f"Could not read configuration: {path}")


class UnknownConfigKeysError(ConfigError):
    """Raised when the TOML configuration has unknown keys."""

    def __init__(self, keys: Collection[str]) -> None:
        """Record the unknown keys."""
        self.keys = tuple(sorted(keys))
        super().__init__("Unknown configuration key(s): " + ", ".join(self.keys))


@dataclass(frozen=True)
class Settings:
    """Parsed command-line and configuration settings."""

    ip: str
    dhcp: bool
    gateway: str
    dns: tuple[str, ...]
    skip_adguard: bool
    skip_sagemcom: bool
    user: str
    password: str | None
    ssh_key: Path | None
    root_password: str | None
    root_key: Path | None
    flash: str | None
    board: str
    hostname: str
    modem_host: str
    sagemcom_password: str
    image_url: str | None
    image: Path | None
    sagemcom_version: str | None
    adguard_version: str
    upstream_dns: tuple[str, ...]
    output: Path
    work_dir: Path
    dry_run: bool
    verbose: bool
    keep_work: bool
    vm_name: str
    vm_template: str


def build_parser() -> argparse.ArgumentParser:
    """Return the command-line parser.

    Returns:
        The configured parser.

    """
    parser = argparse.ArgumentParser(
        prog="build_image",
        description="Build a customized Armbian image for an Orange Pi board.",
    )
    network = parser.add_mutually_exclusive_group()
    network.add_argument("--ip", default=DEFAULT_IP, help="static IPv4 address in CIDR form")
    network.add_argument("--dhcp", action="store_true", help="use DHCP instead of a static address")
    parser.add_argument("--gateway", default=DEFAULT_GATEWAY, help="static network gateway")
    parser.add_argument("--dns", type=_csv, default=DEFAULT_DNS, help="static DNS servers")
    parser.add_argument("--skip-adguard", action="store_true", help="omit AdGuard Home")
    parser.add_argument("--skip-sagemcom", action="store_true", help="omit the sagemcom CLI")
    parser.add_argument("--user", default=DEFAULT_USER, help="login user name")
    parser.add_argument("--password", help="login user password")
    parser.add_argument("--ssh-key", type=Path, help="login user SSH public key file")
    parser.add_argument("--root-password", help="root password")
    parser.add_argument("--root-key", type=Path, help="root SSH public key file")
    parser.add_argument("--flash", help="device that receives the final image")
    parser.add_argument("--board", default=DEFAULT_BOARD, help="Orange Pi board name")
    parser.add_argument("--hostname", default=DEFAULT_HOSTNAME, help="image host name")
    parser.add_argument(
        "--modem-host",
        default=DEFAULT_MODEM_HOST,
        help="sagemcom modem address",
    )
    parser.add_argument(
        "--sagemcom-password",
        default=DEFAULT_SAGEMCOM_PASSWORD,
        help="sagemcom modem password",
    )
    image = parser.add_mutually_exclusive_group()
    image.add_argument("--image-url", help="pinned base image URL")
    image.add_argument("--image", type=Path, help="pinned local base image")
    parser.add_argument("--sagemcom-version", help="sagemcom CLI release version")
    parser.add_argument(
        "--adguard-version",
        default=artifacts.DEFAULT_ADGUARD_VERSION,
        help="AdGuard Home release version",
    )
    parser.add_argument(
        "--upstream-dns",
        type=_csv,
        default=DEFAULT_UPSTREAM_DNS,
        help="AdGuard Home upstream DNS URLs",
    )
    parser.add_argument("--config", type=Path, help="TOML configuration file")
    parser.add_argument("--output", type=Path, help="final image path")
    parser.add_argument(
        "--work-dir",
        type=Path,
        default=Path("work"),
        help="working directory for downloads",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="print external commands without running them",
    )
    parser.add_argument("-v", "--verbose", action="store_true", help="enable debug logging")
    parser.add_argument("--keep-work", action="store_true", help="keep the working directory")
    parser.add_argument(
        "--vm-name",
        default=DEFAULT_VM_NAME,
        help="Lima VM name used on macOS, or auto",
    )
    parser.add_argument(
        "--vm-template",
        default=DEFAULT_VM_TEMPLATE,
        help="Lima template used when a VM must be created",
    )
    return parser


def parse_args(argv: Sequence[str] | None = None) -> Settings:
    """Parse command-line arguments and apply the configuration file.

    Args:
        argv: Argument list, or ``None`` to read ``sys.argv``.

    Returns:
        The parsed settings.

    Raises:
        ConfigError: If the configuration file cannot be read or has unknown
            keys.

    """
    raw = list(sys.argv[1:] if argv is None else argv)
    config_path = _config_path(raw)
    parser = build_parser()
    if config_path is not None:
        parser.set_defaults(**_load_config(config_path))
    namespace = parser.parse_args(raw)
    return _settings(namespace, raw=raw)


def main(argv: Sequence[str] | None = None) -> int:
    """Run the image builder.

    Args:
        argv: Argument list, or ``None`` to read ``sys.argv``.

    Returns:
        Process exit status.

    """
    try:
        settings = parse_args(argv)
        _configure_logging(verbose=settings.verbose)
        _run(settings)
    except (
        ConfigError,
        boards.UnsupportedBoardError,
        boards.BoardNotSupportedError,
        download.DownloadError,
        artifacts.ArtifactError,
        inject.MountError,
        CommandError,
        TemplateError,
    ) as exc:
        sys.stderr.write(f"error: {exc}\n")
        return 1
    return 0


def _run(settings: Settings) -> None:
    """Build, finalize, and optionally flash the image."""
    arch = boards.resolve_board(settings.board)
    _LOGGER.debug("Board %s uses %s", settings.board, arch)
    work_dir = settings.work_dir
    if not settings.dry_run:
        work_dir.mkdir(parents=True, exist_ok=True)
    try:
        base = download.obtain_base_image(
            image=settings.image,
            image_url=settings.image_url,
            work_dir=work_dir,
            dry_run=settings.dry_run,
        )
        payload = _artifacts(settings, work_dir)
        plan = _injection(settings, payload)
        vm_name = settings.vm_name
        if sys.platform == "darwin":
            vm_name = lima.select_vm(
                settings.vm_name,
                work_dir,
                template=settings.vm_template,
                dry_run=settings.dry_run,
            )
        inject.install_payload(
            base.path,
            plan,
            work_dir=work_dir,
            vm_name=vm_name,
            dry_run=settings.dry_run,
        )
        digest = _finalize(base.path, settings.output, dry_run=settings.dry_run)
        if digest is not None:
            _LOGGER.info("Final image: %s", settings.output)
            _LOGGER.info("SHA-256: %s", digest)
        if settings.flash is not None and _flash(
            settings.output,
            settings.flash,
            dry_run=settings.dry_run,
        ):
            _LOGGER.info("Wrote %s to %s", settings.output, settings.flash)
    finally:
        _clean_work_dir(work_dir, settings)


def _artifacts(settings: Settings, work_dir: Path) -> artifacts.Artifacts:
    """Download the payload artifacts selected by the settings."""
    sagemcom: Path | None = None
    if not settings.skip_sagemcom:
        version = settings.sagemcom_version
        if version is None:
            version = artifacts.resolve_sagemcom_version(dry_run=settings.dry_run)
        sagemcom = artifacts.download_sagemcom(version, work_dir, dry_run=settings.dry_run)
    adguard: Path | None = None
    if not settings.skip_adguard:
        adguard = artifacts.download_adguard(
            settings.adguard_version,
            work_dir,
            dry_run=settings.dry_run,
        )
    return artifacts.Artifacts(sagemcom_deb=sagemcom, adguard_binary=adguard)


def _injection(settings: Settings, payload: artifacts.Artifacts) -> inject.Injection:
    """Build the injection plan from the settings and payload."""
    network = inject.NetworkConfig(
        address=None if settings.dhcp else settings.ip,
        gateway=settings.gateway,
        dns=settings.dns,
    )
    credentials = inject.Credentials(
        user=settings.user,
        password=settings.password,
        ssh_key=_read_key(settings.ssh_key),
        root_password=settings.root_password,
        root_key=_read_key(settings.root_key),
    )
    return inject.Injection(
        hostname=settings.hostname,
        network=network,
        credentials=credentials,
        sagemcom_deb=payload.sagemcom_deb,
        adguard_binary=payload.adguard_binary,
        upstream_dns=settings.upstream_dns,
        modem_host=settings.modem_host,
        sagemcom_password=settings.sagemcom_password,
    )


def _read_key(path: Path | None) -> str | None:
    """Return the trimmed contents of a public key file."""
    if path is None:
        return None
    return path.read_text().strip()


def _finalize(image: Path, output: Path, *, dry_run: bool) -> str | None:
    """Copy the final image, write its checksum, and return the digest."""
    if dry_run:
        sys.stdout.write(f"+ copy {image} {output}\n")
        return None
    if image.resolve() != output.resolve():
        output.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(image, output)
    digest = download.sha256_file(output)
    checksum = output.with_name(output.name + ".sha256")
    checksum.write_text(f"{digest}  {output.name}\n")
    return digest


def _flash(image: Path, device: str, *, dry_run: bool) -> bool:
    """Write the image to a device after confirmation."""
    if not dry_run and not _confirm(image, device):
        _LOGGER.info("Flash cancelled.")
        return False
    run(
        ["dd", f"if={image}", f"of={device}", "bs=4M", "conv=fsync", "status=progress"],
        dry_run=dry_run,
    )
    return True


def _confirm(image: Path, device: str) -> bool:
    """Ask for confirmation before a destructive write."""
    message = f"WARNING: writing {image} to {device} erases {device}. Continue? [y/N] "
    answer = input(message)
    return answer.strip().lower() in {"y", "yes"}


def _clean_work_dir(work_dir: Path, settings: Settings) -> None:
    """Remove the working directory unless the settings keep it."""
    if settings.keep_work or settings.dry_run or not work_dir.exists():
        return
    if settings.output.resolve().is_relative_to(work_dir.resolve()):
        return
    shutil.rmtree(work_dir)


def _configure_logging(*, verbose: bool) -> None:
    """Configure console logging."""
    logging.basicConfig(
        level=logging.DEBUG if verbose else logging.INFO,
        format="%(message)s",
        force=True,
    )


def _csv(value: str) -> tuple[str, ...]:
    """Split a comma-separated option into a tuple."""
    items = tuple(item.strip() for item in value.split(",") if item.strip())
    if not items:
        message = "expected at least one comma-separated value"
        raise argparse.ArgumentTypeError(message)
    return items


def _network_selection(
    namespace: argparse.Namespace,
    raw: Sequence[str],
) -> tuple[str, bool]:
    """Return the address and DHCP flag with command-line precedence."""
    if _flag_present(raw, "--dhcp"):
        return DEFAULT_IP, True
    ip = cast("str", namespace.ip)
    if _flag_present(raw, "--ip"):
        return ip, False
    return ip, cast("bool", namespace.dhcp)


def _flag_present(argv: Sequence[str], flag: str) -> bool:
    """Return whether a long option occurs in the argument list."""
    return any(arg == flag or arg.startswith(f"{flag}=") for arg in argv)


def _config_path(argv: Sequence[str] | None) -> Path | None:
    """Return the configuration path from the argument list."""
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--config", type=Path)
    known, _ = parser.parse_known_args(argv)
    path: Path | None = known.config
    return path


def _load_config(path: Path) -> dict[str, object]:
    """Load and validate the TOML configuration file."""
    try:
        data = tomllib.loads(path.read_text())
    except (OSError, tomllib.TOMLDecodeError) as exc:
        raise ConfigReadError(path) from exc
    unknown = set(data) - _CONFIG_KEYS
    if unknown:
        raise UnknownConfigKeysError(unknown)
    return {key: _config_value(key, value) for key, value in data.items()}


def _config_value(key: str, value: object) -> object:
    """Convert a TOML value into the form argparse expects."""
    if key in _CSV_KEYS and isinstance(value, list):
        return ",".join(str(item) for item in value)
    return value


def _settings(namespace: argparse.Namespace, *, raw: Sequence[str]) -> Settings:
    """Convert an argparse namespace into typed settings."""
    ip, dhcp = _network_selection(namespace, raw)
    output: Path | None = namespace.output
    if output is None:
        output = Path(f"{namespace.hostname}.img")
    return Settings(
        ip=ip,
        dhcp=dhcp,
        gateway=cast("str", namespace.gateway),
        dns=cast("tuple[str, ...]", namespace.dns),
        skip_adguard=cast("bool", namespace.skip_adguard),
        skip_sagemcom=cast("bool", namespace.skip_sagemcom),
        user=cast("str", namespace.user),
        password=cast("str | None", namespace.password),
        ssh_key=cast("Path | None", namespace.ssh_key),
        root_password=cast("str | None", namespace.root_password),
        root_key=cast("Path | None", namespace.root_key),
        flash=cast("str | None", namespace.flash),
        board=cast("str", namespace.board),
        hostname=cast("str", namespace.hostname),
        modem_host=cast("str", namespace.modem_host),
        sagemcom_password=cast("str", namespace.sagemcom_password),
        image_url=cast("str | None", namespace.image_url),
        image=cast("Path | None", namespace.image),
        sagemcom_version=cast("str | None", namespace.sagemcom_version),
        adguard_version=cast("str", namespace.adguard_version),
        upstream_dns=cast("tuple[str, ...]", namespace.upstream_dns),
        output=output,
        work_dir=cast("Path", namespace.work_dir),
        dry_run=cast("bool", namespace.dry_run),
        verbose=cast("bool", namespace.verbose),
        keep_work=cast("bool", namespace.keep_work),
        vm_name=cast("str", namespace.vm_name),
        vm_template=cast("str", namespace.vm_template),
    )
