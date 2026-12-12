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


@pytest.fixture(autouse=True)
def _linux_platform(monkeypatch: pytest.MonkeyPatch) -> None:
    """Run injection tests on the Linux backend unless a test selects macOS."""
    monkeypatch.setattr(inject.sys, "platform", "linux")


def _q(path: Path) -> str:
    """Return a resolved, shell-quoted path for remote-script assertions."""
    return shlex.quote(str(path.resolve()))


def _plan(
    *,
    static: bool = True,
    sagemcom: Path | None = None,
    adguard: Path | None = None,
    upstream_dns: tuple[str, ...] = ("https://dns.example/dns-query",),
    modem_host: str = "192.168.2.1",
    sagemcom_password: str = "",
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
        modem_host=modem_host,
        sagemcom_password=sagemcom_password,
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
    service = (tmp_path / "etc/systemd/system/orangepi-provision.service").read_text()
    assert service == inject.PROVISION_SERVICE
    assert "After=network-online.target armbian-resize-filesystem.service\n" in service
    assert "RemainAfterExit=yes" not in service


def test_inject_real_provisioning_template_renders_placeholders(tmp_path: Path) -> None:
    """The committed provisioning script renders both of its placeholders."""
    inject.inject(
        tmp_path,
        _plan(modem_host="10.1.2.3", sagemcom_password="s3cret"),
    )
    content = (tmp_path / "root/provisioning.sh").read_text()
    assert 'host = "10.1.2.3"\n' in content
    assert "SAGEMCOM_PASSWORD=s3cret\n" in content
    assert "@@MODEM_HOST@@" not in content
    assert "@@SAGEMCOM_PASSWORD@@" not in content


def test_inject_custom_config_dir_renders_template(tmp_path: Path) -> None:
    """A caller can point the provisioning template at another directory."""
    config_dir = tmp_path / "config"
    config_dir.mkdir()
    (config_dir / "provisioning.sh").write_text(
        '#!/bin/sh\nmodem="@@MODEM_HOST@@"\npassword="@@SAGEMCOM_PASSWORD@@"\n',
    )
    root = tmp_path / "root"
    inject.inject(
        root,
        _plan(modem_host="10.9.9.9", sagemcom_password="secret"),
        config_dir=config_dir,
    )
    assert (root / "root/provisioning.sh").read_text() == (
        '#!/bin/sh\nmodem="10.9.9.9"\npassword="secret"\n'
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


EXPECTED_ADGUARD_YAML = """\
schema_version: 35
http:
  address: 192.168.2.9:80
dns:
  bind_hosts:
    - 192.168.2.9
  port: 53
  upstream_dns:
    - https://one.example/dns-query
    - https://two.example/dns-query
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


def test_inject_sagemcom_and_adguard_write_expected_paths(tmp_path: Path) -> None:
    """Both payloads are written to their final image locations."""
    deb = tmp_path / "source" / "sagemcom_1.1.0_armhf.deb"
    deb.parent.mkdir()
    deb.write_bytes(b"deb")
    binary = tmp_path / "source" / "AdGuardHome"
    binary.write_bytes(b"bin")
    root = tmp_path / "root"
    inject.inject(
        root,
        _plan(
            sagemcom=deb,
            adguard=binary,
            upstream_dns=(
                "https://one.example/dns-query",
                "https://two.example/dns-query",
            ),
        ),
    )
    payload = root / "root/payload"
    assert (payload / "sagemcom_1.1.0_armhf.deb").read_bytes() == b"deb"
    assert (payload / "sagemcom_1.1.0_armhf.deb").stat().st_mode & 0o777 == 0o644
    assert not (payload / "AdGuardHome").exists()
    adguard = root / "opt/AdGuardHome/AdGuardHome"
    assert adguard.read_bytes() == b"bin"
    assert adguard.stat().st_mode & 0o777 == 0o755
    assert (root / "opt/AdGuardHome/AdGuardHome.yaml").read_text() == EXPECTED_ADGUARD_YAML
    assert (root / "opt/AdGuardHome/AdGuardHome.yaml").stat().st_mode & 0o777 == 0o644
    service = (root / "etc/systemd/system/AdGuardHome.service").read_text()
    assert (root / "etc/systemd/system/AdGuardHome.service").stat().st_mode & 0o777 == 0o644
    assert service == inject.ADGUARD_SERVICE
    assert "Type=simple\n" in service
    assert "WorkingDirectory=/opt/AdGuardHome\n" in service
    assert "ExecStart=/opt/AdGuardHome/AdGuardHome -c /opt/AdGuardHome/AdGuardHome.yaml\n" in (
        service
    )
    assert "Restart=always\n" in service
    assert "WantedBy=multi-user.target\n" in service
    assert not (root / "etc/adguard-upstream-dns").exists()


def test_inject_adguard_dhcp_listens_on_all_interfaces(tmp_path: Path) -> None:
    """DHCP networking makes AdGuard listen on every interface."""
    binary = tmp_path / "source" / "AdGuardHome"
    binary.parent.mkdir()
    binary.write_bytes(b"bin")
    root = tmp_path / "root"
    inject.inject(root, _plan(static=False, adguard=binary))
    config = (root / "opt/AdGuardHome/AdGuardHome.yaml").read_text()
    assert "  address: 0.0.0.0:80\n" in config
    assert "    - 0.0.0.0\n" in config


@pytest.mark.parametrize(
    ("address", "expected"),
    [
        ("192.168.2.9/24", "192.168.2.9"),
        ("10.0.0.5", "10.0.0.5"),
        (None, "0.0.0.0"),
    ],
)
def test_adguard_host_returns_listen_address(address: str | None, expected: str) -> None:
    """The AdGuard listen address is the host part of the static address."""
    network = inject.NetworkConfig(address=address, gateway="192.168.2.1", dns=("1.1.1.1",))
    assert inject._adguard_host(network) == expected


@pytest.mark.parametrize(
    ("urls", "expected"),
    [
        ((), ""),
        (("https://one.example",), "    - https://one.example"),
        (
            ("https://one.example", "https://two.example"),
            "    - https://one.example\n    - https://two.example",
        ),
    ],
)
def test_upstream_dns_block_renders_yaml_items(
    urls: tuple[str, ...],
    expected: str,
) -> None:
    """The upstream DNS list renders as YAML list items."""
    assert inject._upstream_dns_block(urls) == expected


def test_inject_sagemcom_only_writes_deb_payload(tmp_path: Path) -> None:
    """A sagemcom-only image writes the deb and no AdGuard files."""
    deb = tmp_path / "source" / "sagemcom_1.1.0_armhf.deb"
    deb.parent.mkdir()
    deb.write_bytes(b"deb")
    root = tmp_path / "root"
    inject.inject(root, _plan(sagemcom=deb))
    assert (root / "root/payload/sagemcom_1.1.0_armhf.deb").read_bytes() == b"deb"
    assert not (root / "opt/AdGuardHome").exists()


def test_inject_adguard_only_writes_opt_files(tmp_path: Path) -> None:
    """An AdGuard-only image writes the binary, config, and unit."""
    binary = tmp_path / "source" / "AdGuardHome"
    binary.parent.mkdir()
    binary.write_bytes(b"bin")
    root = tmp_path / "root"
    inject.inject(root, _plan(adguard=binary))
    assert (root / "opt/AdGuardHome/AdGuardHome").read_bytes() == b"bin"
    assert (root / "opt/AdGuardHome/AdGuardHome.yaml").exists()
    assert (root / "etc/systemd/system/AdGuardHome.service").exists()
    assert not (root / "root/payload").exists()


def test_inject_no_payload_creates_no_payload_directories(tmp_path: Path) -> None:
    """Skipping both payloads creates no payload directories."""
    root = tmp_path / "root"
    inject.inject(root, _plan())
    assert not (root / "root/payload").exists()
    assert not (root / "opt/AdGuardHome").exists()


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


def test_inject_linux_dry_run_prints_payload_copies(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the payload copy operations for the host backend."""
    deb = tmp_path / "source" / "sagemcom_1.1.0_armhf.deb"
    deb.parent.mkdir()
    deb.write_bytes(b"deb")
    binary = tmp_path / "source" / "AdGuardHome"
    binary.write_bytes(b"bin")
    root = tmp_path / "root"
    inject.inject(root, _plan(sagemcom=deb, adguard=binary), dry_run=True)
    output = capsys.readouterr().out
    assert f"+ copy {deb.resolve()} {root / 'root/payload' / deb.name}\n" in output
    assert f"+ copy {binary.resolve()} {root / 'opt/AdGuardHome/AdGuardHome'}\n" in output
    assert not root.exists()


def test_inject_linux_writes_directly_without_limactl(tmp_path: Path) -> None:
    """The Linux backend writes through the host filesystem."""
    with patch("subprocess.run", return_value=completed()) as mock_run:
        inject.inject(tmp_path, _plan())
    assert (tmp_path / "etc/hostname").read_text() == "adguard\n"
    mock_run.assert_not_called()


def test_inject_macos_routes_operations_through_limactl(tmp_path: Path) -> None:
    """macOS renders one script and runs it inside the Lima VM."""
    config_dir = tmp_path / "config"
    config_dir.mkdir()
    (config_dir / "provisioning.sh").write_text(
        '#!/bin/sh\nmodem="@@MODEM_HOST@@"\npassword="@@SAGEMCOM_PASSWORD@@"\n',
    )
    root = tmp_path / "root"
    plan = _plan(static=False, modem_host="10.1.2.3", sagemcom_password="s3cret")
    with patch("orangepi_image.inject.sys.platform", "darwin"):
        with patch("subprocess.run", return_value=completed()) as mock_run:
            inject.inject(root, plan, config_dir=config_dir, vm_name="test-vm")
    assert mock_run.call_count == 1
    assert mock_run.call_args.args == (["limactl", "shell", "test-vm", "--", "sudo", "bash", "-s"],)
    assert mock_run.call_args.kwargs["check"] is False
    assert mock_run.call_args.kwargs["capture_output"] is True
    assert mock_run.call_args.kwargs["text"] is True
    script = mock_run.call_args.kwargs["input"]
    assert isinstance(script, str)
    assert script.startswith("set -eu\n")
    hostname = root / "etc/hostname"
    assert (
        f"mkdir -p {_q(hostname.parent)}\n"
        f"cat > {_q(hostname)} <<'EOF'\n"
        "adguard\n"
        "EOF\n"
        f"chmod 644 {_q(hostname)}"
    ) in script
    hosts = root / "etc/hosts"
    assert (
        f"cat > {_q(hosts)} <<'EOF'\n127.0.1.1 adguard.local adguard\nEOF\nchmod 644 {_q(hosts)}"
    ) in script
    assert f"rm -f {_q(root / 'etc/netplan/10-dhcp-all-interfaces.yaml')}" in script
    netplan = root / "etc/netplan/30-ethernets-dhcp.yaml"
    assert f"cat > {_q(netplan)} <<'EOF'\n{inject.DHCP_NETPLAN}EOF" in script
    avahi = root / "etc/avahi/avahi-daemon.conf"
    assert (
        f"cat > {_q(avahi)} <<'EOF'\n[server]\nhost-name=adguard\ndomain-name=local\nEOF"
    ) in script
    login = root / "root/.not_logged_in_yet"
    assert (
        f"cat > {_q(login)} <<'EOF'\n"
        'PRESET_ROOT_PASSWORD="rootpw"\n'
        'PRESET_ROOT_SSH_KEY="ssh-rsa BBB"\n'
        'PRESET_USER_NAME="mark"\n'
        'PRESET_USER_PASSWORD="pw"\n'
        'PRESET_USER_SSH_KEY="ssh-rsa AAA"\n'
        'PRESET_DEFAULT_REALNAME="mark"\n'
        "EOF"
    ) in script
    provisioning = root / "root/provisioning.sh"
    assert (
        f"cat > {_q(provisioning)} <<'EOF'\n"
        "#!/bin/sh\n"
        'modem="10.1.2.3"\n'
        'password="s3cret"\n'
        "EOF\n"
        f"chmod 755 {_q(provisioning)}"
    ) in script
    service = root / "etc/systemd/system/orangepi-provision.service"
    assert f"cat > {_q(service)} <<'EOF'\n{inject.PROVISION_SERVICE}EOF" in script
    assert not root.exists()


def test_inject_macos_real_provisioning_uses_safe_heredoc_delimiter(
    tmp_path: Path,
) -> None:
    """The real script contains EOF lines, so the remote heredoc uses EOF_."""
    root = tmp_path / "root"
    with patch("orangepi_image.inject.sys.platform", "darwin"):
        with patch("subprocess.run", return_value=completed()) as mock_run:
            inject.inject(
                root,
                _plan(modem_host="10.1.2.3", sagemcom_password="s3cret"),
            )
    script = mock_run.call_args.kwargs["input"]
    assert isinstance(script, str)
    provisioning = root / "root/provisioning.sh"
    assert f"cat > {_q(provisioning)} <<'EOF_'\n" in script
    assert 'host = "10.1.2.3"\n' in script
    assert "SAGEMCOM_PASSWORD=s3cret\n" in script
    assert f"chmod 755 {_q(provisioning)}" in script


def test_inject_macos_copies_payloads_from_shared_work_dir(tmp_path: Path) -> None:
    """The VM copies payload files from the shared work directory."""
    work = tmp_path / "work"
    deb = work / "sagemcom_1.1.0_armhf.deb"
    deb.parent.mkdir()
    deb.write_bytes(b"deb")
    binary = work / "adguard" / "AdGuardHome" / "AdGuardHome"
    binary.parent.mkdir(parents=True)
    binary.write_bytes(b"bin")
    root = tmp_path / "mnt"
    config_dir = tmp_path / "config"
    config_dir.mkdir()
    (config_dir / "provisioning.sh").write_text("#!/bin/sh\n")
    plan = _plan(
        sagemcom=deb,
        adguard=binary,
        upstream_dns=(
            "https://one.example/dns-query",
            "https://two.example/dns-query",
        ),
    )
    with patch("orangepi_image.inject.sys.platform", "darwin"):
        with patch("subprocess.run", return_value=completed()) as mock_run:
            inject.inject(root, plan, config_dir=config_dir, vm_name="test-vm")
    script = mock_run.call_args.kwargs["input"]
    assert isinstance(script, str)
    assert (f"install -D -m 644 {_q(deb)} {_q(root / 'root/payload' / deb.name)}") in script
    assert (f"install -D -m 755 {_q(binary)} {_q(root / 'opt/AdGuardHome/AdGuardHome')}") in script
    assert (f"cat > {_q(root / 'opt/AdGuardHome/AdGuardHome.yaml')} <<'EOF'\n") in script
    assert "schema_version: 35\n" in script
    assert "  address: 192.168.2.9:80\n" in script
    assert "      addresses: [192.168.2.9/24]\n" in script
    assert "    - https://one.example/dns-query\n" in script
    assert (f"cat > {_q(root / 'etc/systemd/system/AdGuardHome.service')} <<'EOF'\n") in script


def test_inject_macos_dry_run_prints_remote_script(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints the invocation and the generated remote script."""
    root = tmp_path / "root"
    with patch("orangepi_image.inject.sys.platform", "darwin"):
        with patch("subprocess.run") as mock_run:
            inject.inject(root, _plan(), dry_run=True)
    output = capsys.readouterr().out
    assert "+ limactl shell orangepi-build -- sudo bash -s\n" in output
    assert f"cat > {_q(root / 'etc/hostname')} <<'EOF'\n" in output
    assert "chmod 644" in output
    assert "rm -f" in output
    assert not root.exists()
    mock_run.assert_not_called()


def test_install_payload_macos_uses_vm_for_mount_and_injection(
    tmp_path: Path,
) -> None:
    """The macOS install sequence mounts and injects inside the same VM."""
    image = tmp_path / "base.img"
    work_dir = tmp_path / "work"
    outputs = [
        completed("/dev/loop0\n"),
        completed(),
        completed(),
        completed(),
        completed(),
    ]
    with patch("orangepi_image.inject.sys.platform", "darwin"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            inject.install_payload(
                image,
                _plan(),
                work_dir=work_dir,
                vm_name="test-vm",
            )
    assert mock_run.call_count == 5
    assert mock_run.call_args_list[0].args[0][:4] == [
        "limactl",
        "shell",
        "test-vm",
        "--",
    ]
    assert mock_run.call_args_list[1].args[0][:4] == [
        "limactl",
        "shell",
        "test-vm",
        "--",
    ]
    inject_call = mock_run.call_args_list[2]
    assert inject_call.args[0] == [
        "limactl",
        "shell",
        "test-vm",
        "--",
        "sudo",
        "bash",
        "-s",
    ]
    assert inject_call.kwargs["capture_output"] is True
    assert isinstance(inject_call.kwargs["input"], str)
    assert mock_run.call_args_list[3].args[0][:4] == [
        "limactl",
        "shell",
        "test-vm",
        "--",
    ]
    assert mock_run.call_args_list[4].args[0][:4] == [
        "limactl",
        "shell",
        "test-vm",
        "--",
    ]
    assert not (work_dir / "mnt/etc/hostname").exists()


def test_inject_unsupported_platform_raises(tmp_path: Path) -> None:
    """An unsupported host platform raises before writing any file."""
    with patch("orangepi_image.inject.sys.platform", "win32"):
        with pytest.raises(
            inject.UnsupportedPlatformError,
            match=re.escape("Unsupported host platform: win32"),
        ):
            inject.inject(tmp_path, _plan())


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
