# The release workflow rewrites `version` and `sha256` on every release.
# The package is Apple Silicon only and the release binaries target macOS 14
# (Sonoma) or newer, so that version is the supported floor.
cask "sagemcom" do
  version "1.2.0"
  sha256 "a6bc85fe976a7da8c9b658bdda15e7a287714f46176da8aaa8bcc557eb1ec015"

  url "https://github.com/mbuckaway/sagemcom-cli-rs/releases/download/v#{version}/sagemcom-#{version}.pkg"
  name "sagemcom"
  desc "CLI and connectivity monitor for Sagemcom F@st modems"
  homepage "https://github.com/mbuckaway/sagemcom-cli-rs"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on arch: :arm64
  depends_on macos: :sonoma

  pkg "sagemcom-#{version}.pkg"

  uninstall launchctl: "ca.buckaway.sagemcom-daemon",
            pkgutil:   "com.mbuckaway.sagemcom",
            delete:    [
              "/usr/local/bin/sagemcom",
              "/usr/local/bin/sagemcom-daemon",
              "/usr/local/libexec/sagemcom",
              "/usr/local/share/doc/sagemcom",
              "/usr/local/share/sagemcom",
            ]

  caveats <<~EOS
    The sagemcom daemon does not start automatically.
    To install, authorize and start the daemon, run:
      sagemcom-daemon install
      sagemcom-daemon authorize
      sagemcom-daemon start
    authorize is a one-time step: it launches the app bundle so macOS asks for
    Local Network access. Click Allow, or enable "Sagemcom Daemon" under
    System Settings > Privacy & Security > Local Network if no prompt appears.
  EOS
end
