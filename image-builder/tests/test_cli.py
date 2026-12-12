#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Unit tests for the command-line interface."""

import argparse
import hashlib
import json
import re
import shlex
from dataclasses import replace
from pathlib import Path
from unittest.mock import call, patch

import pytest

from orangepi_image import cli
from tests.support import completed, completed_bytes

MOUNT_CALLS = 5


def _image(tmp_path: Path) -> Path:
    """Return a small local base image."""
    image = tmp_path / "base.img"
    image.write_bytes(b"image")
    return image


def _write_config_file(path: Path, content: str | None) -> None:
    """Create a configuration file when content is supplied."""
    if content is not None:
        path.write_text(content)


def _mount_outputs() -> list[object]:
    """Return completed results for one Linux mount cycle."""
    return [
        completed("/dev/loop0\n"),
        completed(),
        completed(),
        completed(),
        completed(),
    ]


def _skip_artifacts() -> list[str]:
    """Return the arguments that omit both payload artifacts."""
    return ["--skip-sagemcom", "--skip-adguard"]


def _build_args(image: Path, work: Path, output: Path, *extra: str) -> list[str]:
    """Return a complete argument list for a local-image build."""
    return [
        "--image",
        str(image),
        "--work-dir",
        str(work),
        "--output",
        str(output),
        *_skip_artifacts(),
        *extra,
    ]


def test_parse_args_defaults_match_contract() -> None:
    """The parser applies every documented default."""
    settings = cli.parse_args([])
    assert (
        settings.ip,
        settings.dhcp,
        settings.gateway,
        settings.dns,
        settings.skip_adguard,
        settings.skip_sagemcom,
        settings.user,
        settings.board,
        settings.hostname,
        settings.modem_host,
        settings.sagemcom_password,
        settings.adguard_version,
        settings.upstream_dns,
        settings.output,
        settings.work_dir,
        settings.vm_name,
        settings.vm_template,
        settings.image,
        settings.image_url,
        settings.password,
        settings.ssh_key,
        settings.root_password,
        settings.root_key,
        settings.sagemcom_version,
        settings.flash,
        settings.dry_run,
        settings.verbose,
        settings.keep_work,
    ) == (
        cli.DEFAULT_IP,
        False,
        cli.DEFAULT_GATEWAY,
        ("192.168.2.1", "1.1.1.1"),
        False,
        False,
        "mark",
        "orangepizero",
        "adguard",
        "192.168.2.1",
        "",
        "v1.0.2",
        (
            "https://dns.adguard-dns.com/dns-query",
            "https://dns.quad9.net/dns-query",
        ),
        Path("adguard.img"),
        Path("work"),
        "auto",
        "template:ubuntu-24.04",
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        False,
        False,
        False,
    )


def test_parse_args_dhcp_and_dns_override_static_defaults() -> None:
    """DHCP and a single DNS server are parsed as specified."""
    settings = cli.parse_args(["--dhcp", "--dns", "9.9.9.9"])
    assert (settings.dhcp, settings.dns) == (True, ("9.9.9.9",))


def test_parse_args_static_ip_and_gateway_are_kept() -> None:
    """A static address and gateway are parsed as specified."""
    settings = cli.parse_args(
        ["--ip", "10.0.0.2/24", "--gateway", "10.0.0.1", "--dns", "10.0.0.1,9.9.9.9"],
    )
    assert (settings.ip, settings.gateway, settings.dns) == (
        "10.0.0.2/24",
        "10.0.0.1",
        ("10.0.0.1", "9.9.9.9"),
    )


def test_parse_args_ip_and_dhcp_are_mutually_exclusive() -> None:
    """Supplying both static and DHCP networking is a usage error."""
    # logic-coverage-exempt: T-12 argparse raises SystemExit with usage text;
    # the stable contract is the exit code.
    with pytest.raises(SystemExit) as excinfo:
        cli.parse_args(["--ip", "10.0.0.2/24", "--dhcp"])
    assert excinfo.value.code == 2


def test_parse_args_adguard_version_and_flags_are_parsed() -> None:
    """Version, flags, paths, and credentials are parsed."""
    settings = cli.parse_args(
        [
            "--adguard-version",
            "v1.2.3",
            "--sagemcom-version",
            "1.1.0",
            "--verbose",
            "--keep-work",
            "--skip-adguard",
            "--skip-sagemcom",
            "--user",
            "alice",
            "--password",
            "pw",
            "--ssh-key",
            "user.pub",
            "--root-password",
            "rootpw",
            "--root-key",
            "root.pub",
            "--flash",
            "/dev/sdz",
            "--vm-name",
            "test-vm",
            "--vm-template",
            "template:debian-12",
            "--upstream-dns",
            "https://one.test/dns-query",
            "--modem-host",
            "10.1.2.3",
            "--sagemcom-password",
            "s3cret",
        ],
    )
    assert (
        settings.adguard_version,
        settings.sagemcom_version,
        settings.verbose,
        settings.keep_work,
        settings.skip_adguard,
        settings.skip_sagemcom,
        settings.user,
        settings.password,
        settings.ssh_key,
        settings.root_password,
        settings.root_key,
        settings.flash,
        settings.vm_name,
        settings.vm_template,
        settings.upstream_dns,
        settings.modem_host,
        settings.sagemcom_password,
    ) == (
        "v1.2.3",
        "1.1.0",
        True,
        True,
        True,
        True,
        "alice",
        "pw",
        Path("user.pub"),
        "rootpw",
        Path("root.pub"),
        "/dev/sdz",
        "test-vm",
        "template:debian-12",
        ("https://one.test/dns-query",),
        "10.1.2.3",
        "s3cret",
    )


def test_parse_args_config_sets_defaults(tmp_path: Path) -> None:
    """A TOML file supplies defaults for every option."""
    config = tmp_path / "config.toml"
    config.write_text(
        'hostname = "router"\n'
        'user = "alice"\n'
        "dhcp = true\n"
        'dns = ["9.9.9.9", "8.8.8.8"]\n'
        'output = "router.img"\n'
        'modem_host = "10.9.9.9"\n'
        'sagemcom_password = "pw"\n'
        'vm_template = "template:debian-12"\n',
    )
    settings = cli.parse_args(["--config", str(config)])
    assert (
        settings.hostname,
        settings.user,
        settings.dhcp,
        settings.dns,
        settings.output,
        settings.modem_host,
        settings.sagemcom_password,
        settings.vm_template,
    ) == (
        "router",
        "alice",
        True,
        ("9.9.9.9", "8.8.8.8"),
        Path("router.img"),
        "10.9.9.9",
        "pw",
        "template:debian-12",
    )


def test_parse_args_cli_overrides_config(tmp_path: Path) -> None:
    """Command-line values override configuration values."""
    config = tmp_path / "config.toml"
    config.write_text('hostname = "router"\ndns = ["9.9.9.9"]\n')
    settings = cli.parse_args(
        ["--config", str(config), "--hostname", "edge", "--dns", "1.1.1.1"],
    )
    assert (settings.hostname, settings.dns) == ("edge", ("1.1.1.1",))


def test_parse_args_cli_ip_overrides_config_dhcp(tmp_path: Path) -> None:
    """An explicit static address overrides DHCP from the configuration."""
    config = tmp_path / "config.toml"
    config.write_text("dhcp = true\n")
    settings = cli.parse_args(["--config", str(config), "--ip", "10.0.0.2/24"])
    assert (settings.ip, settings.dhcp) == ("10.0.0.2/24", False)


def test_parse_args_cli_dhcp_overrides_config_ip(tmp_path: Path) -> None:
    """An explicit DHCP flag overrides a static address from the configuration."""
    config = tmp_path / "config.toml"
    config.write_text('ip = "10.0.0.2/24"\n')
    settings = cli.parse_args(["--config", str(config), "--dhcp"])
    assert settings.dhcp is True


def test_parse_args_equals_form_for_ip_is_detected() -> None:
    """The ``--ip=value`` form also selects static networking."""
    settings = cli.parse_args(["--ip=10.0.0.3/24"])
    assert (settings.ip, settings.dhcp) == ("10.0.0.3/24", False)


def test_parse_args_unknown_config_key_raises(tmp_path: Path) -> None:
    """An unknown TOML key raises a configuration error."""
    config = tmp_path / "config.toml"
    config.write_text('bogus = "value"\n')
    with pytest.raises(cli.UnknownConfigKeysError, match=re.escape("bogus")):
        cli.parse_args(["--config", str(config)])


@pytest.mark.parametrize("content", ["not = [toml", None])
def test_parse_args_unreadable_config_raises(tmp_path: Path, content: str | None) -> None:
    """A missing or malformed TOML file raises a configuration error."""
    config = tmp_path / "config.toml"
    _write_config_file(config, content)
    with pytest.raises(cli.ConfigReadError, match=re.escape("Could not read configuration")):
        cli.parse_args(["--config", str(config)])


def test_csv_empty_value_raises_argument_type_error() -> None:
    """An empty comma-separated value is rejected."""
    with pytest.raises(argparse.ArgumentTypeError, match=re.escape("at least one")):
        cli._csv(" , ")


def test_main_local_image_builds_output_and_removes_work(tmp_path: Path) -> None:
    """A local-image build writes the output and removes the work directory."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    output = tmp_path / "final.img"
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=_mount_outputs()) as mock_run:
            result = cli.main(_build_args(image, work, output))
    assert result == 0
    assert output.read_bytes() == b"image"
    assert output.with_name("final.img.sha256").read_text() == (
        f"{hashlib.sha256(b'image').hexdigest()}  final.img\n"
    )
    assert not work.exists()
    assert len(mock_run.call_args_list) == MOUNT_CALLS


def test_main_keep_work_preserves_injected_files(tmp_path: Path) -> None:
    """Keeping the work directory exposes the injected files."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    output = tmp_path / "final.img"
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=_mount_outputs()):
            result = cli.main(_build_args(image, work, output, "--keep-work"))
    assert result == 0
    assert (work / "mnt/etc/hostname").read_text() == "adguard\n"


def test_main_dhcp_writes_dhcp_netplan(tmp_path: Path) -> None:
    """The DHCP flag selects the DHCP netplan file."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    output = tmp_path / "final.img"
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=_mount_outputs()):
            result = cli.main(_build_args(image, work, output, "--keep-work", "--dhcp"))
    assert result == 0
    assert (work / "mnt/etc/netplan/30-ethernets-dhcp.yaml").exists()


def test_main_output_inside_work_dir_is_not_removed(tmp_path: Path) -> None:
    """An output inside the work directory keeps the work directory."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    output = work / "final.img"
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=_mount_outputs()):
            result = cli.main(_build_args(image, work, output))
    assert result == 0
    assert output.exists()
    assert work.exists()


def test_main_output_equals_image_skips_copy(tmp_path: Path) -> None:
    """When output and image are the same file the copy is skipped."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=_mount_outputs()):
            result = cli.main(_build_args(image, work, image))
    assert result == 0
    assert image.read_bytes() == b"image"
    assert image.with_name("base.img.sha256").exists()


def test_main_dry_run_prints_commands_without_side_effects(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run prints downloads, mounts, and the copy without running them."""
    work = tmp_path / "work"
    output = tmp_path / "final.img"
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run") as mock_run:
            result = cli.main(
                [
                    "--dry-run",
                    "-v",
                    "--work-dir",
                    str(work),
                    "--output",
                    str(output),
                ],
            )
    text = capsys.readouterr().out
    assert result == 0
    assert f"+ curl -fsSL {cli.download.BASE_IMAGE_URL}.sha\n" in text
    assert f"+ curl -fL -o {work}/base.img.xz {cli.download.BASE_IMAGE_URL}\n" in text
    assert "-fsSIL" not in text
    assert "sagemcom_latest_armhf.deb" in text
    assert "AdGuardHome_linux_armv7.tar.gz" in text
    assert "+ losetup -Pf --show" in text
    assert f"+ copy {work}/base.img {output}" in text
    assert not output.exists()
    assert not work.exists()
    mock_run.assert_not_called()


def test_main_dry_run_flash_prints_dd_without_prompt(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Dry-run flash prints the dd command without confirmation."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    output = tmp_path / "final.img"
    with patch("builtins.input") as mock_input:
        with patch("subprocess.run") as mock_run:
            result = cli.main(
                _build_args(image, work, output, "--dry-run", "--flash", "/dev/sdz"),
            )
    assert result == 0
    assert f"+ dd if={output} of=/dev/sdz bs=4M conv=fsync status=progress" in (
        capsys.readouterr().out
    )
    mock_input.assert_not_called()
    mock_run.assert_not_called()


@pytest.mark.parametrize(
    ("board", "message"),
    [
        ("orangepizero2", "Board is not supported yet"),
        ("unknown", "Unknown Orange Pi board"),
    ],
)
def test_main_invalid_board_returns_error(
    board: str,
    message: str,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """An unusable board fails before any external command runs."""
    with patch("subprocess.run") as mock_run:
        result = cli.main(["--board", board])
    assert result == 1
    assert message in capsys.readouterr().err
    mock_run.assert_not_called()


def test_main_payloads_are_downloaded_and_injected(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Both payload artifacts are downloaded, verified, and copied."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    work.mkdir()
    output = tmp_path / "final.img"
    deb = work / "sagemcom_1.1.0_armhf.deb"
    deb.write_bytes(b"deb")
    tarball = work / "AdGuardHome_linux_armv7.tar.gz"
    tarball.write_bytes(b"tar")
    binary = work / "adguard/AdGuardHome/AdGuardHome"
    binary.parent.mkdir(parents=True)
    binary.write_bytes(b"bin")
    monkeypatch.setitem(cli.artifacts.ADGUARD_SHA256, "1.0.2", hashlib.sha256(b"tar").hexdigest())
    user_key = tmp_path / "user.pub"
    user_key.write_text("ssh-rsa USER\n")
    root_key = tmp_path / "root.pub"
    root_key.write_text("ssh-rsa ROOT\n")
    outputs = [
        completed_bytes(f"{hashlib.sha256(b'deb').hexdigest()}  {deb.name}\n".encode()),
        completed(),
        completed(),
        completed(),
        *_mount_outputs(),
    ]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs):
            result = cli.main(
                [
                    "--image",
                    str(image),
                    "--work-dir",
                    str(work),
                    "--output",
                    str(output),
                    "--keep-work",
                    "--sagemcom-version",
                    "1.1.0",
                    "--ssh-key",
                    str(user_key),
                    "--root-key",
                    str(root_key),
                    "--modem-host",
                    "10.1.2.3",
                    "--sagemcom-password",
                    "s3cret",
                ],
            )
    assert result == 0
    payload = work / "mnt/root/payload"
    assert (payload / deb.name).read_bytes() == b"deb"
    assert not (payload / "AdGuardHome").exists()
    adguard = work / "mnt/opt/AdGuardHome/AdGuardHome"
    assert adguard.read_bytes() == b"bin"
    adguard_config = (work / "mnt/opt/AdGuardHome/AdGuardHome.yaml").read_text()
    assert "  address: 192.168.2.9:80\n" in adguard_config
    assert "    - https://dns.adguard-dns.com/dns-query\n" in adguard_config
    assert "    - https://dns.quad9.net/dns-query\n" in adguard_config
    assert (work / "mnt/etc/systemd/system/AdGuardHome.service").exists()
    assert not (work / "mnt/etc/adguard-upstream-dns").exists()
    login = (work / "mnt/root/.not_logged_in_yet").read_text()
    assert 'PRESET_USER_SSH_KEY="ssh-rsa USER"\n' in login
    assert 'PRESET_ROOT_SSH_KEY="ssh-rsa ROOT"\n' in login
    provisioning = (work / "mnt/root/provisioning.sh").read_text()
    assert 'host = "10.1.2.3"\n' in provisioning
    assert "SAGEMCOM_PASSWORD=s3cret\n" in provisioning


def test_main_latest_sagemcom_version_is_resolved(tmp_path: Path) -> None:
    """An omitted sagemcom version is resolved from the release API."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    work.mkdir()
    output = tmp_path / "final.img"
    deb = work / "sagemcom_1.2.0_armhf.deb"
    deb.write_bytes(b"deb")
    outputs = [
        completed_bytes(b'{"tag_name": "v1.2.0"}'),
        completed_bytes(f"{hashlib.sha256(b'deb').hexdigest()}  {deb.name}\n".encode()),
        completed(),
        *_mount_outputs(),
    ]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            result = cli.main(
                [
                    "--image",
                    str(image),
                    "--work-dir",
                    str(work),
                    "--output",
                    str(output),
                    "--keep-work",
                    "--skip-adguard",
                ],
            )
    assert result == 0
    assert mock_run.call_args_list[0] == call(
        ["curl", "-fsSL", cli.artifacts.SAGEMCOM_LATEST_URL],
        check=False,
        capture_output=True,
        text=False,
    )
    assert (work / "mnt/root/payload/sagemcom_1.2.0_armhf.deb").read_bytes() == b"deb"


def test_main_adguard_only_payload_is_injected(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Turning off sagemcom leaves only the AdGuard payload."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    work.mkdir()
    output = tmp_path / "final.img"
    tarball = work / "AdGuardHome_linux_armv7.tar.gz"
    tarball.write_bytes(b"tar")
    binary = work / "adguard/AdGuardHome/AdGuardHome"
    binary.parent.mkdir(parents=True)
    binary.write_bytes(b"bin")
    monkeypatch.setitem(cli.artifacts.ADGUARD_SHA256, "1.0.2", hashlib.sha256(b"tar").hexdigest())
    outputs = [completed(), completed(), *_mount_outputs()]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs):
            result = cli.main(
                [
                    "--image",
                    str(image),
                    "--work-dir",
                    str(work),
                    "--output",
                    str(output),
                    "--keep-work",
                    "--skip-sagemcom",
                ],
            )
    assert result == 0
    assert (work / "mnt/opt/AdGuardHome/AdGuardHome").read_bytes() == b"bin"
    assert (work / "mnt/opt/AdGuardHome/AdGuardHome.yaml").exists()
    assert (work / "mnt/etc/systemd/system/AdGuardHome.service").exists()
    assert not (work / "mnt/root/payload").exists()


def test_main_macos_selects_writable_vm_for_mount_and_injection(
    tmp_path: Path,
) -> None:
    """The macOS build resolves a VM and uses it for mount and injection."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    output = tmp_path / "final.img"
    vms = json.dumps({"name": "traillens-ci", "status": "Running"}) + "\n"
    probe = work.resolve() / ".lima-write-probe"
    probe_script = f"touch {shlex.quote(str(probe))} && rm -f {shlex.quote(str(probe))}"
    outputs = [
        completed(vms),
        completed(),
        completed("/dev/loop0\n"),
        completed(),
        completed(),
        completed(),
        completed(),
    ]
    with patch("orangepi_image.inject.sys.platform", "darwin"):
        with patch("subprocess.run", side_effect=outputs) as mock_run:
            result = cli.main(
                [
                    "--image",
                    str(image),
                    "--work-dir",
                    str(work),
                    "--output",
                    str(output),
                    *_skip_artifacts(),
                ],
            )
    assert result == 0
    assert mock_run.call_args_list[0] == call(
        ["limactl", "list", "--json"],
        check=False,
        capture_output=True,
        text=True,
    )
    assert mock_run.call_args_list[1] == call(
        ["limactl", "shell", "traillens-ci", "--", "sh", "-c", probe_script],
        check=False,
        capture_output=True,
        text=True,
    )
    assert mock_run.call_args_list[2].args[0][:4] == [
        "limactl",
        "shell",
        "traillens-ci",
        "--",
    ]
    inject_call = mock_run.call_args_list[4]
    assert inject_call.args[0] == [
        "limactl",
        "shell",
        "traillens-ci",
        "--",
        "sudo",
        "bash",
        "-s",
    ]
    assert isinstance(inject_call.kwargs["input"], str)
    assert output.exists()


def test_main_flash_after_confirmation_writes_device(tmp_path: Path) -> None:
    """A confirmed flash runs dd after the image is written."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    output = tmp_path / "final.img"
    message = f"WARNING: writing {output} to /dev/sdz erases /dev/sdz. Continue? [y/N] "
    with patch("builtins.input", return_value="yes") as mock_input:
        with patch("orangepi_image.inject.sys.platform", "linux"):
            with patch("subprocess.run", side_effect=[*_mount_outputs(), completed()]) as mock_run:
                result = cli.main(
                    _build_args(image, work, output, "--flash", "/dev/sdz"),
                )
    assert result == 0
    mock_input.assert_called_once_with(message)
    assert mock_run.call_args_list[-1] == call(
        [
            "dd",
            f"if={output}",
            "of=/dev/sdz",
            "bs=4M",
            "conv=fsync",
            "status=progress",
        ],
        check=False,
        capture_output=False,
        text=True,
    )


def test_main_declined_flash_skips_device_write(tmp_path: Path) -> None:
    """A declined flash writes no device."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    output = tmp_path / "final.img"
    message = f"WARNING: writing {output} to /dev/sdz erases /dev/sdz. Continue? [y/N] "
    with patch("builtins.input", return_value="no") as mock_input:
        with patch("orangepi_image.inject.sys.platform", "linux"):
            with patch("subprocess.run", side_effect=_mount_outputs()) as mock_run:
                result = cli.main(
                    _build_args(image, work, output, "--flash", "/dev/sdz"),
                )
    assert result == 0
    mock_input.assert_called_once_with(message)
    assert len(mock_run.call_args_list) == MOUNT_CALLS


def test_main_mount_failure_returns_error(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A failed mount is reported and the command exits with status 1."""
    image = _image(tmp_path)
    work = tmp_path / "work"
    output = tmp_path / "final.img"
    outputs = [completed("/dev/loop0\n"), completed(), completed(returncode=1), completed()]
    with patch("orangepi_image.inject.sys.platform", "linux"):
        with patch("subprocess.run", side_effect=outputs):
            result = cli.main(_build_args(image, work, output))
    assert result == 1
    assert "Command failed (1)" in capsys.readouterr().err


def _prepare_work_dir(work: Path, exists: bool) -> None:
    """Create the work directory for a decision-table row."""
    if exists:
        work.mkdir()
        (work / "downloaded").write_text("data")


@pytest.mark.parametrize(
    ("keep_work", "dry_run", "exists", "removed"),
    [
        (False, False, False, False),
        (False, False, True, True),
        (False, True, False, False),
        (False, True, True, False),
        (True, False, False, False),
        (True, False, True, False),
        (True, True, False, False),
        (True, True, True, False),
    ],
)
def test_clean_work_dir_decision_table_removes_only_completed_builds(
    tmp_path: Path,
    keep_work: bool,
    dry_run: bool,
    exists: bool,
    removed: bool,
) -> None:
    """The work directory is removed only for a completed, unkept build."""
    work = tmp_path / "work"
    _prepare_work_dir(work, exists)
    settings = replace(
        cli.parse_args([]),
        keep_work=keep_work,
        dry_run=dry_run,
        work_dir=work,
        output=tmp_path / "final.img",
    )
    cli._clean_work_dir(work, settings)
    assert work.exists() == (exists and not removed)
