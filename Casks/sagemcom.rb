# The release workflow rewrites `version` and `sha256` on every release.
# The package is Apple Silicon only and the release binaries target macOS 14
# (Sonoma) or newer, so that version is the supported floor.
cask "sagemcom" do
  version "0.9.0-rc.2"
  sha256 :no_check # placeholder; the release workflow writes the pkg digest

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
              "/usr/local/share/doc/sagemcom",
              "/usr/local/share/sagemcom",
            ]

  caveats <<~EOS
    The sagemcom daemon does not start automatically.
    To install and start the daemon, run:
      sagemcom-daemon install
      sagemcom-daemon start
  EOS
end
