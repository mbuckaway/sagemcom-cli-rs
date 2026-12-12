sagemcom macOS package (Apple Silicon)

This package installs the sagemcom command-line client and the
sagemcom-daemon connectivity monitor. It runs on arm64 Macs only.

What the package installs
-------------------------

  /usr/local/bin/sagemcom
      the CLI client

  /usr/local/bin/sagemcom-daemon
      the connectivity monitor

  /usr/local/libexec/sagemcom/sagemcom-daemon.app
      the daemon app bundle; macOS uses its bundle identity to ask
      for Local Network permission before the daemon contacts the modem

  /usr/local/share/sagemcom/packaging
      the LaunchAgent template and the systemd template that
      `sagemcom-daemon install` reads

  /usr/local/share/doc/sagemcom
      the licence, this README.txt, and daemon.toml.example

The package does not install a service. It does not write into your home
directory. It does not start the daemon.

Verify the package
------------------

Run these commands before you install the package:

  pkgutil --check-signature sagemcom-<version>.pkg
  spctl --assess --type install sagemcom-<version>.pkg

pkgutil prints the signing identity. spctl prints "accepted" when
Gatekeeper accepts the package.

Install
-------

The supported install and update path is the Homebrew cask, which runs this
package:

  brew tap mbuckaway/sagemcom-cli-rs https://github.com/mbuckaway/sagemcom-cli-rs
  brew trust mbuckaway/sagemcom-cli-rs
  brew install --cask sagemcom

This README ships inside the pkg; a direct install is equivalent:

  sudo installer -pkg sagemcom-<version>.pkg -target /
  sagemcom --version
  sagemcom-daemon --version

The two version lines must match the package version.

Configure the daemon
--------------------

The daemon reads ~/.config/sagemcom/daemon.toml. Create the file:

  sagemcom-daemon init

Then set modem.host in the file. The parser rejects an unknown key, so a
typo fails at startup with exit code 2. The file
/usr/local/share/doc/sagemcom/daemon.toml.example lists every key, its
default and its range.

The password is not a config key, and this package never holds it. The
daemon reads the password from the SAGEMCOM_PASSWORD environment variable
(SAGEMCOM_PW is the fallback), or from ~/.config/sagemcom/.env with mode
0600:

  umask 077
  printf 'SAGEMCOM_PASSWORD=%s\n' 'THE_MODEM_PASSWORD' \
    > ~/.config/sagemcom/.env
  chmod 600 ~/.config/sagemcom/.env

Do not pass the password on a command line. The process list and the
shell history would show it.

Install the user service
------------------------

  sagemcom-daemon install
  sagemcom-daemon authorize
  sagemcom-daemon start

install writes ~/Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist and
prints the launchctl bootstrap line; it does not run the line. authorize is
a one-time step: it launches the installed app bundle so macOS asks for
Local Network access. Click Allow, or enable "Sagemcom Daemon" under System
Settings > Privacy & Security > Local Network if no prompt appears. Without
it the daemon cannot reach the modem. start runs
launchctl bootstrap (or kickstart -k when the label is already loaded). The
manual equivalent is:

  launchctl bootstrap "gui/$(id -u)" \
    "$HOME/Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist"

The daemon writes its own rotating log:

  ~/Library/Logs/sagemcom-daemon.log       current file, mode 0600
  ~/Library/Logs/sagemcom-daemon.log.1-4   four rotations, 10 MiB each

launchd stderr still lands in ~/Library/Logs/sagemcom-daemon.err.log. Use
--log-file PATH or SAGEMCOM_LOG_FILE to choose another path.

Check the service:

  sagemcom daemon status
  tail -n 50 ~/Library/Logs/sagemcom-daemon.log
  tail -n 50 ~/Library/Logs/sagemcom-daemon.err.log

WARNING: with the default config the daemon reboots the modem after 5
consecutive failed checks. It reboots at most once per 30 minutes and at
most 12 times per daemon run (the in-memory window resets on restart).
Check that modem.host in ~/.config/sagemcom/daemon.toml is correct before
you start the service. A wrong host looks like a dead modem, and the daemon
will reboot a healthy one.

Remove the service and the package
----------------------------------

Run the daemon command first. The LaunchAgent lives in your home, and the
package scripts must not touch it:

  sagemcom-daemon uninstall
  sudo rm -rf /usr/local/bin/sagemcom /usr/local/bin/sagemcom-daemon
  sudo rm -rf /usr/local/libexec/sagemcom
  sudo rm -rf /usr/local/share/sagemcom /usr/local/share/doc/sagemcom
  sudo pkgutil --forget com.mbuckaway.sagemcom

uninstall stops the job and removes the plist. It leaves the config and
the logs. Remove them only if you do not want them:

  rm -rf ~/.config/sagemcom
  rm -f ~/Library/Logs/sagemcom-daemon.log
  rm -f ~/Library/Logs/sagemcom-daemon.err.log

More detail is in docs/runbooks/daemon-install.md in the source tree.
