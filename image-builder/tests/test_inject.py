#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Unit tests for image mounting, injection, and unmounting."""

import re
import shlex
from pathlib import Path
from unittest.mock import call, patch

import pytest

from orangepi_image import inject
from orangepi_image.shell import CommandError
from tests.support import completed


def _plan(
    *,
    static: bool = True,
    sagemcom: Path | None = None,
    adguard: Path | None = None,
    upstream_dns: tuple[str, ...] = ("https://dns.example/dns-query",),
) -> inject.Injection:
    """Return an injection plan for a test."""
    return inject.Injection(
        hostname="adguard",
        network=inject.NetworkConfig(
            address="192.168.2.9/24" if static else None,
            gateway="192.168.2.1",
            dns=("192.168.2.1", "1.1.1.1"),
        ),
        credentials=inject.Credentials(
            user="mark",
            password="pw",
            ssh_key="ssh-rsa AAA",
            root_password="rootpw",
            root_key="ssh-rsa BBB",
        ),
        sagemcom_deb=sagemcom,
        adguard_binary=adguard,
        upstream_dns=upstream_dns,
    )


def _linux_calls(image: Path, mountpoint: Path) -> list[object]:
    """Return the expected Linux mount and unmount calls."""
    return [
        call(
            ["losetup", "-Pf", "--show", str(image)],
            check=False,
            capture_output=True,
            text=True,
        ),
        call(["partprobe", "/dev/loop0"], check=False, capture_output=False, text=True),
        call(
            ["mount", "/dev/loop0p1", str(mountpoint)],
            check=False,
            capture_output=False,
            text=True,
        ),
        call(["umount", "-R", str(mountpoint)], check=False, capture_output=False, text=True),
        call(["losetup", "-d", "/dev/loop0"], check=False, capture_output=False, text=True),
    ]


def test_inject_static_network_writes_expected_files(tmp_path: Path) -> None:
    """Static networking writes host, netplan, avahi, and login files."""
    netplan = tmp_path / "etc/netplan"
    netplan.mkdir(parents=True)
    (netplan / "10-dhcp-all-interfaces.yaml").write_text("old")
    inject.inject(tmp_path, _plan())
    assert (tmp_path / "etc/hostname").read_text() == "adguard\n"
    assert (tmp_path / "etc/hosts").read_text() == ("127.0.1.1 adguard.local adguard\n")
    assert (netplan / "30-ethernets-static.yaml").read_text() == (
        "network:\n"
        "  version: 2\n"
        "  ethernets:\n"
        "    eth0:\n"
        "      addresses: [192.168.2.9/24]\n"
        "      routes:\n"
        "        - to: default\n"
        "          via: 192.168.2.1\n"
        "      nameservers:\n"
        "        addresses: [192.168.2.1, 1.1.1.1]\n"
    )
    assert not (netplan / "10-dhcp-all-interfaces.yaml").exists()


def test_inject_avahi_and_login_files_have_expected_content(tmp_path: Path) -> None:
    """The avahi host name and first-login credentials are rendered."""
    inject.inject(tmp_path, _plan())
    assert (tmp_path / "etc/avahi/avahi-daemon.conf").read_text() == (
        "[server]\nhost-name=adguard\ndomain-name=local\n"
    )
    assert (tmp_path / "root/.not_logged_in_yet").read_text() == (
        'PRESET_ROOT_PASSWORD="rootpw"\n'
        'PRESET_ROOT_SSH_KEY="ssh-rsa BBB"\n'
        'PRESET_USER_NAME="mark"\n'
        'PRESET_USER_PASSWORD="pw"\n'
        'PRESET_USER_SSH_KEY="ssh-rsa AAA"\n'
        'PRESET_DEFAULT_REALNAME="mark"\n'
    )


def test_inject_provisioning_files_have_expected_modes(tmp_path: Path) -> None:
    """The provisioning script is executable and the service is present."""
    inject.inject(tmp_path, _plan())
    script = tmp_path / "root/provisioning.sh"
    assert script.stat().st_mode & 0o777 == 0o755
    assert script.read_text().startswith("#!/bin/sh\n")
    assert (tmp_path / "etc/systemd/system/orangepi-provision.service").read_text() == (
        inject.PROVISION_SERVICE
    )


def test_inject_dhcp_network_writes_dhcp_file(tmp_path: Path) -> None:
    """DHCP networking writes the DHCP netplan file only."""
    inject.inject(tmp_path, _plan(static=False))
    netplan = tmp_path / "etc/netplan"
    assert (netplan / "30-ethernets-dhcp.yaml").read_text() == inject.DHCP_NETPLAN
    assert not (netplan / "30-ethernets-static.yaml").exists()


def test_inject_missing_credentials_render_empty_values(tmp_path: Path) -> None:
    """Absent passwords and keys render as empty strings."""
    plan = inject.Injection(
        hostname="adguard",
        network=inject.NetworkConfig(
            address=None,
            gateway="192.168.2.1",
            dns=("1.1.1.1",),
        ),
        credentials=inject.Credentials(user="mark"),
    )
    inject.inject(tmp_path, plan)
    content = (tmp_path / "root/.not_logged_in_yet").read_text()
    assert 'PRESET_ROOT_PASSWORD=""\n' in content
    assert 'PRESET_USER_SSH_KEY=""\n' in content


def test_inject_both_payload_files_copies_contents_and_modes(tmp_path: Path) -> None:
    """Both payload files are copied with the expected modes."""
    deb = tmp_path / "source" / "sagemcom_1.1.0_armhf.deb"
    deb.parent.mkdir()
    deb.write_bytes(b"deb")
    binary = tmp_path / "source" / "AdGuardHome"
    binary.write_bytes(b"bin")
    inject.inject(tmp_path / "root", _plan(sagemcom=deb, adguard=binary))
    payload = tmp_path / "root/root/payload"
    assert (payload / "sagemcom_1.1.0_armhf.deb").read_bytes() == b"deb"
    assert (payload / "sagemcom_1.1.0_armhf.deb").stat().st_mode & 0o777 == 0o644
    assert (payload / "AdGuardHome").read_bytes() == b"bin"
    assert (payload / "AdGuardHome").stat().st_mode & 0o777 == 0o755
    assert (tmp_path / "root/etc/adguard-upstream-dns").read_text() == (
        "https://dns.example/dns-query\n"
    )


@pytest.mark.parametrize(
    ("sagemcom", "adguard", "expected"),
    [
        (True, False, ["sagemcom_1.1.0_armhf.deb"]),
        (False, True, ["AdGuardHome"]),
    ],
)
def test_inject_payload_selection_copies_requested_files(
    tmp_path: Path,
    sagemcom: bool,
    adguard: bool,
    expected: list[str],
) -> None:
    """Only the selected payload files are copied."""
    deb = tmp_path / "source" / "sagemcom_1.1.0_armhf.deb"
    deb.parent.mkdir()
    deb.write_bytes(b"deb")
    binary = tmp_path / "source" / "AdGuardHome"
    binary.write_bytes(b"bin")
    plan = _plan(
        sagemcom=deb if sagemcom else None,
        adguard=binary if adguard else None,
    )
    inject.inject(tmp_path / "root", plan)
    payload = tmp_path / "root/root/payload"
    assert sorted(path.name for path in payload.iterdir()) == expected


def test_inject_no_payload_creates_no_payload_directory(tmp_path: Path) -> None:
    """Skipping both payloads creates no payload directory."""
    inject.inject(tmp_path / "root", _plan())
    assert not (tmp_path / "root/root/payload").exists()
    assert not (tmp_path / "root/etc/adguard-upstream-dns").exists()


def test_inject_adguard_without_upstream_dns_writes_no_dns_file(tmp_path: Path) -> None:
    """AdGuard without an upstream list writes no DNS config file."""
    binary = tmp_path / "source" / "AdGuardHome"
    binary.parent.mkdir()
    binary.write_bytes(b"bin")
    inject.inject(tmp_path / "root", _plan(adguard=binary, upstream_dns=()))
    assert not (tmp_path / "root/etc/adguard-upstream-dns").exists()


def test_inject_dry_run_prints_writes_and_creates_nothing(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints each write and leaves the filesystem untouched."""
    root = tmp_path / "root"
    inject.inject(root, _plan(), dry_run=True)
    output = capsys.readouterr().out
    assert f"+ write {root / 'etc/hostname'}\n" in output
    assert f"+ remove {root / 'etc/netplan/10-dhcp-all-interfaces.yaml'}\n" in output
    assert not root.exists()


def test_mounted_image_linux_mounts_and_unmounts(tmp_path: Path) -> None:
    """Linux mounts the partition and detaches the loop device."""
    image = tmp_path / "base.img"
    mountpoint = tmp_path / "mnt"
    outputs = [completed("/dev/loop0\n"), completed(), completed(), completed(), completed()]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            with inject.mounted_image(image, mountpoint) as root:
                assert root == mountpoint
                assert mountpoint.is_dir()
    assert mock_run.call_args_list == _linux_calls(image, mountpoint)


def test_mounted_image_linux_body_error_still_unmounts(tmp_path: Path) -> None:
    """An error inside the context still unmounts and detaches."""
    image = tmp_path / "base.img"
    mountpoint = tmp_path / "mnt"
    outputs = [completed("/dev/loop0\n"), completed(), completed(), completed(), completed()]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            with pytest.raises(ValueError, match=re.escape("body failed")):
                with inject.mounted_image(image, mountpoint):
                    message = "body failed"
                    raise ValueError(message)
    assert mock_run.call_args_list == _linux_calls(image, mountpoint)


def test_mounted_image_linux_partprobe_failure_detaches_loop(tmp_path: Path) -> None:
    """A failed partition probe detaches the loop without unmounting."""
    image = tmp_path / "base.img"
    mountpoint = tmp_path / "mnt"
    outputs = [completed("/dev/loop0\n"), completed(returncode=1), completed()]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            with pytest.raises(CommandError, match=re.escape("Command failed")):
                with inject.mounted_image(image, mountpoint):
                    pytest.fail("the context body must not run")
    assert mock_run.call_args_list == [
        call(
            ["losetup", "-Pf", "--show", str(image)],
            check=False,
            capture_output=True,
            text=True,
        ),
        call(["partprobe", "/dev/loop0"], check=False, capture_output=False, text=True),
        call(["losetup", "-d", "/dev/loop0"], check=False, capture_output=False, text=True),
    ]


def test_mounted_image_linux_mount_failure_detaches_loop(tmp_path: Path) -> None:
    """A failed mount detaches the loop without unmounting."""
    image = tmp_path / "base.img"
    mountpoint = tmp_path / "mnt"
    outputs = [completed("/dev/loop0\n"), completed(), completed(returncode=1), completed()]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            with pytest.raises(CommandError, match=re.escape("Command failed")):
                with inject.mounted_image(image, mountpoint):
                    pytest.fail("the context body must not run")
    assert mock_run.call_args_list == [
        call(
            ["losetup", "-Pf", "--show", str(image)],
            check=False,
            capture_output=True,
            text=True,
        ),
        call(["partprobe", "/dev/loop0"], check=False, capture_output=False, text=True),
        call(
            ["mount", "/dev/loop0p1", str(mountpoint)],
            check=False,
            capture_output=False,
            text=True,
        ),
        call(["losetup", "-d", "/dev/loop0"], check=False, capture_output=False, text=True),
    ]


def test_mounted_image_linux_umount_failure_still_detaches_loop(tmp_path: Path) -> None:
    """A failed unmount still detaches the loop device."""
    image = tmp_path / "base.img"
    mountpoint = tmp_path / "mnt"
    outputs = [
        completed("/dev/loop0\n"),
        completed(),
        completed(),
        completed(returncode=1),
        completed(),
    ]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            with pytest.raises(CommandError, match=re.escape("Command failed")):
                with inject.mounted_image(image, mountpoint):
                    pass
    assert mock_run.call_args_list[-1] == call(
        ["losetup", "-d", "/dev/loop0"],
        check=False,
        capture_output=False,
        text=True,
    )


def test_mounted_image_linux_dry_run_prints_commands(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints mount commands and creates no mount point."""
    image = tmp_path / "base.img"
    mountpoint = tmp_path / "mnt"
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run") as mock_run:
            with inject.mounted_image(image, mountpoint, dry_run=True) as root:
                assert root == mountpoint
    output = capsys.readouterr().out
    assert f"+ losetup -Pf --show {image}\n" in output
    assert "+ partprobe '<loop>'\n" in output
    assert f"+ mount '<loop>p1' {mountpoint}\n" in output
    assert f"+ umount -R {mountpoint}\n" in output
    assert "+ losetup -d '<loop>'\n" in output
    assert not mountpoint.exists()
    mock_run.assert_not_called()


def test_mounted_image_macos_mounts_and_unmounts(tmp_path: Path) -> None:
    """The macOS backend runs the mount commands inside the Lima VM."""
    image = tmp_path / "base.img"
    mountpoint = tmp_path / "mnt"
    outputs = [completed("/dev/loop0\n"), completed(), completed(), completed()]
    setup = (
        f"loop=$(losetup -Pf --show {shlex.quote(str(image))}) && "
        'partprobe "$loop" && printf "%s" "$loop"'
    )
    with patch("orangepi_image.inject.sys.platform", "darwin"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            with inject.mounted_image(
                image,
                mountpoint,
                vm_name="test-vm",
            ) as root:
                assert root == mountpoint
    expected = [
        call(
            ["limactl", "shell", "test-vm", "--", "sudo", "bash", "-c", setup],
            check=False,
            capture_output=True,
            text=True,
        ),
        call(
            [
                "limactl",
                "shell",
                "test-vm",
                "--",
                "sudo",
                "bash",
                "-c",
                shlex.join(["mount", "/dev/loop0p1", str(mountpoint)]),
            ],
            check=False,
            capture_output=True,
            text=True,
        ),
        call(
            [
                "limactl",
                "shell",
                "test-vm",
                "--",
                "sudo",
                "bash",
                "-c",
                shlex.join(["umount", "-R", str(mountpoint)]),
            ],
            check=False,
            capture_output=True,
            text=True,
        ),
        call(
            [
                "limactl",
                "shell",
                "test-vm",
                "--",
                "sudo",
                "bash",
                "-c",
                shlex.join(["losetup", "-d", "/dev/loop0"]),
            ],
            check=False,
            capture_output=True,
            text=True,
        ),
    ]
    assert mock_run.call_args_list == expected


def test_mounted_image_macos_mount_failure_detaches_loop(tmp_path: Path) -> None:
    """A failed Lima mount detaches the loop without unmounting."""
    image = tmp_path / "base.img"
    mountpoint = tmp_path / "mnt"
    outputs = [completed("/dev/loop0\n"), completed(returncode=1), completed()]
    with patch("orangepi_image.inject.sys.platform", "darwin"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            with pytest.raises(CommandError, match=re.escape("Command failed")):
                with inject.mounted_image(image, mountpoint):
                    pytest.fail("the context body must not run")
    assert len(mock_run.call_args_list) == 3
    assert mock_run.call_args_list[-1].args[0][-1] == shlex.join(
        ["losetup", "-d", "/dev/loop0"],
    )


def test_mounted_image_macos_umount_failure_still_detaches_loop(tmp_path: Path) -> None:
    """A failed Lima unmount still detaches the loop device."""
    image = tmp_path / "base.img"
    mountpoint = tmp_path / "mnt"
    outputs = [
        completed("/dev/loop0\n"),
        completed(),
        completed(returncode=1),
        completed(),
    ]
    with patch("orangepi_image.inject.sys.platform", "darwin"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            with pytest.raises(CommandError, match=re.escape("Command failed")):
                with inject.mounted_image(image, mountpoint):
                    pass
    assert mock_run.call_args_list[-1] == call(
        [
            "limactl",
            "shell",
            "orangepi-build",
            "--",
            "sudo",
            "bash",
            "-c",
            shlex.join(["losetup", "-d", "/dev/loop0"]),
        ],
        check=False,
        capture_output=True,
        text=True,
    )


def test_mounted_image_unsupported_platform_raises() -> None:
    """An unsupported host platform raises before running any command."""
    with patch("orangepi_image.inject.sys.platform", "win32"):
        with patch("subprocess.run") as mock_run:
            with pytest.raises(
                inject.UnsupportedPlatformError,
                match=re.escape("Unsupported host platform: win32"),
            ):
                with inject.mounted_image(Path("base.img"), Path("mnt")):
                    pytest.fail("the context body must not run")
    mock_run.assert_not_called()


def test_install_payload_mounts_injects_and_unmounts(tmp_path: Path) -> None:
    """The install step writes into the mounted root filesystem."""
    image = tmp_path / "base.img"
    work_dir = tmp_path / "work"
    outputs = [completed("/dev/loop0\n"), completed(), completed(), completed(), completed()]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs):
            inject.install_payload(image, _plan(), work_dir=work_dir)
    assert (work_dir / "mnt/etc/hostname").read_text() == "adguard\n"


def test_install_payload_resolves_relative_paths(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Relative image and work paths become absolute before mounting."""
    monkeypatch.chdir(tmp_path)
    (tmp_path / "base.img").write_bytes(b"image")
    outputs = [completed("/dev/loop0\n"), completed(), completed(), completed(), completed()]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            inject.install_payload(Path("base.img"), _plan(), work_dir=Path("work"))
    assert mock_run.call_args_list[0] == call(
        ["losetup", "-Pf", "--show", str(tmp_path / "base.img")],
        check=False,
        capture_output=True,
        text=True,
    )
    assert (tmp_path / "work/mnt/etc/hostname").read_text() == "adguard\n"
