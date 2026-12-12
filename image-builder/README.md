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
`losetup`, `partprobe`, and `mount`. On macOS it runs the same commands in a Lima
VM named `orangepi-build` (change the name with `--vm-name`).
