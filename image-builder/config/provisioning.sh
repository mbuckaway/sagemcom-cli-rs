#!/bin/sh
# SPDX-License-Identifier: MIT
#
# First-boot provisioning for the Orange Pi Zero image: install Avahi and
# the sagemcom daemon, activate AdGuard Home, then disable this unit.
#
# orangepi-provision.service runs this once as root. Before writing the
# file, the image builder substitutes the modem host and password tokens.

set -eu
umask 077
export DEBIAN_FRONTEND=noninteractive

# A completed run leaves this marker; systemd retries the unit after an
# unclean boot, and every step below would otherwise repeat.
if [ -f /root/.provisioned ]; then
  exit 0
fi

die() {
  printf 'provisioning: %s\n' "$*" >&2
  exit 1
}

apt-get update || die "apt-get update failed"
apt-get install -y --no-install-recommends avahi-daemon libnss-mdns \
  || die "failed to install Avahi"
systemctl enable --now avahi-daemon || die "failed to start avahi-daemon"

# The deb is only present in images built with the sagemcom payload; when
# the glob matches nothing, $1 stays the literal pattern and we skip it.
set -- /root/payload/*.deb
if [ -e "$1" ]; then
  dpkg -i /root/payload/*.deb || die "failed to install the sagemcom deb"
  if ! id sagemcom >/dev/null 2>&1; then
    useradd -r -m -d /var/lib/sagemcom -s /usr/sbin/nologin sagemcom \
      || die "failed to create the sagemcom account"
  fi

  user_config=/var/lib/sagemcom/.config
  sagemcom_cfg=$user_config/sagemcom
  unit=$user_config/systemd/user/sagemcom-daemon.service
  mkdir -p "$sagemcom_cfg" "$user_config/systemd/user/default.target.wants" \
    || die "failed to create the sagemcom directories"

  cat > "$sagemcom_cfg/daemon.toml" <<'EOF' || die "failed to write daemon.toml"
[modem]
host = "@@MODEM_HOST@@"
EOF

  cat > "$sagemcom_cfg/.env" <<'EOF' || die "failed to write the env file"
SAGEMCOM_PASSWORD=@@SAGEMCOM_PASSWORD@@
EOF

  cat > "$unit" <<'EOF' || die "failed to write the user unit"
[Unit]
Description=sagemcom modem daemon
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/usr/bin/sagemcom-daemon --config /var/lib/sagemcom/.config/sagemcom/daemon.toml --env-file /var/lib/sagemcom/.config/sagemcom/.env
Restart=on-failure
RestartSec=10
TimeoutStopSec=10
UMask=0077

[Install]
WantedBy=default.target
EOF

  # Enable the user unit and linger statically: no user manager runs yet
  # during first boot, so systemctl --user cannot do this for us.
  ln -sf ../sagemcom-daemon.service \
    "$user_config/systemd/user/default.target.wants/sagemcom-daemon.service" \
    || die "failed to enable the user unit"
  mkdir -p /var/lib/systemd/linger || die "failed to create the linger dir"
  touch /var/lib/systemd/linger/sagemcom || die "failed to enable linger"

  chown -R sagemcom:sagemcom "$user_config" \
    || die "failed to chown the sagemcom config"
  chmod 600 "$sagemcom_cfg/.env" || die "failed to secure the env file"
fi

# The image builder has already placed the binary, config, and unit.
if [ -x /opt/AdGuardHome/AdGuardHome ]; then
  systemctl enable --now AdGuardHome || die "failed to start AdGuardHome"
fi

systemctl enable --now ssh || die "failed to start ssh"

# Only a fully successful run reaches this cleanup.
rm -rf /root/payload || die "failed to remove the payload"
touch /root/.provisioned || die "failed to write the marker"
systemctl disable orangepi-provision.service \
  || die "failed to disable orangepi-provision.service"
