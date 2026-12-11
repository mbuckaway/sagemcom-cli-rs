# apt repository signing key

The apt repository is signed with a private GPG key held in the GitHub Actions
secret `APT_SIGNING_KEY`. The secret is never committed.

`.github/workflows/apt-repo.yml` imports the secret at release time, signs
`dists/stable/InRelease`, and exports the corresponding public key as
`sagemcom-archive-keyring.gpg` into the published GitHub Pages root
(`https://mbuckaway.github.io/sagemcom-cli-rs/`). No public key file is
committed here; `scripts/install.sh` downloads the published keyring at install
time.

To rotate the key: replace the `APT_SIGNING_KEY` secret with a new key, then
tell every installed client to fetch the new keyring, because each client's
`Signed-By` pins the installed keyring file.
