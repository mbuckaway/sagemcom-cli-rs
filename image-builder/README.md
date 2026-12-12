# orangepi-image-builder

Build a customized Armbian image for the Orange Pi Zero.

## What it does

The `build_image` console script downloads the current Ubuntu 26 (26.04 `resolute`) minimal Armbian
image for the Orange Pi Zero, downloads the pre-built sagemcom armhf `.deb` and the
AdGuard Home armv7 binary, then mounts the image, writes the payload and config, and
unmounts it. The result is a flash-ready `.img`.

It runs on macOS (via a Lima VM for the ext4 mount) and Linux (native loop-mount),
detected automatically.

## Usage

Build an image from the current Armbian release with the default settings:

```sh
build_image
```

Use a pinned local image, keep the working directory, and print every external command:

```sh
build_image --image /path/to/base.img --keep-work --dry-run
```

Load options from a TOML file and override one value on the command line:

```sh
build_image --config build.toml --hostname edge
```

The builder requires `curl`, `xz`, and `tar`. On Linux it mounts the image with
`losetup`, `partprobe`, and `mount`.

## macOS prerequisite

The macOS backend runs `losetup`, `partprobe`, `mount`, and every rootfs file
operation inside a Lima VM. The host cannot mount ext4, so the VM must mount the
work directory read-write at the same absolute path as the host.

The builder auto-discovers a VM that can write to the work directory. It probes
running VMs first, then other VMs. When no VM can write to the work directory,
it creates `orangepi-build` with the `--vm-template` value (default
`template:ubuntu-24.04`). Use `--vm-name <name>` to select a specific VM, or
`--vm-name auto` (the default) to auto-discover.

To prepare a VM yourself, start one like this:

```sh
limactl start --name orangepi-build \
  --mount-only '<work-dir>:<work-dir>:w' \
  template:ubuntu-24.04
```

Replace `<work-dir>` with the absolute path of the builder work directory (the
`--work-dir` value, normally the `work` directory under the current directory).

Install the mount tools inside the VM:

```sh
limactl shell orangepi-build -- sudo apt-get update
limactl shell orangepi-build -- sudo apt-get install -y util-linux e2fsprogs parted
```

`util-linux` provides `losetup`, `parted` provides `partprobe`, and `e2fsprogs`
provides the ext4 tools.
