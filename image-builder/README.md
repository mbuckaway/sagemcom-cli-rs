# orangepi-image-builder

Build a customized Armbian image for the Orange Pi Zero.

## What it does

`build_image.py` downloads the current Ubuntu 26 (26.04 `resolute`) minimal Armbian
image for the Orange Pi Zero, downloads the pre-built sagemcom armhf `.deb` and the
AdGuard Home armv7 binary, then mounts the image, writes the payload and config, and
unmounts it. The result is a flash-ready `.img`.

It runs on macOS (via a Lima VM for the ext4 mount) and Linux (native loop-mount),
detected automatically.

## Status

Scaffold. The CLI, download, artifacts, inject, and templates modules follow.
