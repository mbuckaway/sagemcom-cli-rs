# Runbook — the Linux apt repository on GitHub Pages

**Status:** the archive is built and signed by `.github/workflows/apt-repo.yml` on every published,
non-prerelease `v*` release. No release has run it yet.

**Decides:** the published repository layout, the signing key, what `scripts/install.sh` writes on a
client, and the rebuild/rotation procedure when the archive or the key must change.

**Applies to:** the repo owner/operator who publishes the archive, and any Linux consumer who installs
from it.

**Companions:** `docs/CI-AND-RELEASE.md` §6.10 (the release-side description),
`docs/runbooks/release.md` §10 (publishing), `docs/runbooks/updating.md` (the consumer side),
`${HOME}/.agents/runbooks/brew-cask-apt-repo.md` (the agents-repo runbook).

---

## 1. What is published

Base URL: `https://mbuckaway.github.io/sagemcom-cli-rs/`

```
https://mbuckaway.github.io/sagemcom-cli-rs/
├── install.sh
├── sagemcom-archive-keyring.gpg
├── pool/main/
│   ├── sagemcom_<version>_amd64.deb
│   ├── sagemcom_<version>_arm64.deb
│   └── sagemcom_<version>_armhf.deb
└── dists/stable/
    ├── InRelease                      # clearsigned Release
    ├── Release
    └── main/
        ├── binary-amd64/{Packages,Packages.gz}
        ├── binary-arm64/{Packages,Packages.gz}
        └── binary-armhf/{Packages,Packages.gz}
```

`Release` carries `Suite: stable`, `Codename: stable`, `Components: main` and
`Architectures: amd64 arm64 armhf`. `InRelease` is the clearsigned form; apt prefers it and falls back
to `Release` + `Release.gpg` only if it is absent (this archive publishes `InRelease` only).

The keyring is exported from the same key that signs `InRelease`, so the archive is self-contained.
No private key and no committed public keyring live in the repository; the public half is produced at
publish time.

## 2. What `scripts/install.sh` does on a client

The script is Linux-only and refuses to run elsewhere (it prints the Homebrew line and exits 0 on
macOS). It:

1. Checks `dpkg --print-architecture` is `amd64`, `arm64` or `armhf`; anything else is exit 1.
2. Uses `sudo` unless already root.
3. Creates `/usr/share/keyrings` and `/etc/apt/sources.list.d`.
4. Downloads `sagemcom-archive-keyring.gpg` to
   `/usr/share/keyrings/sagemcom-archive-keyring.gpg`, mode `0644`, and refuses an empty file.
5. Writes `/etc/apt/sources.list.d/sagemcom.sources`, mode `0644`:

   ```
   Types: deb
   URIs: https://mbuckaway.github.io/sagemcom-cli-rs/
   Suites: stable
   Components: main
   Signed-By: /usr/share/keyrings/sagemcom-archive-keyring.gpg
   ```

6. Runs `apt-get update` and `apt-get install -y sagemcom`.

`--dry-run` prints every command and changes nothing; `--help` prints usage. After the first run, a
plain `apt update && apt upgrade sagemcom` is the update path.

## 3. When the archive is rebuilt

`.github/workflows/apt-repo.yml` runs on `release: types: [published]`. It skips a prerelease tag (a
`-` in the tag name) and a dispatch rehearsal, so `stable` only moves for a final release.

The job:

1. Resolves `DEB_VERSION` from `v<version>`.
2. Downloads `sagemcom_<deb_version>_{amd64,arm64,armhf}.deb` from the release with `gh release
   download`, and asserts each file is non-empty.
3. Copies the debs into `pool/main/` and runs, per architecture:

   ```sh
   apt-ftparchive --arch "$arch" packages pool/main \
     > "dists/stable/main/binary-$arch/Packages"
   gzip -9 -kf "dists/stable/main/binary-$arch/Packages"
   ```

4. Writes `dists/stable/Release`:

   ```sh
   apt-ftparchive \
     -o APT::FTPArchive::Release::Origin=sagemcom \
     -o APT::FTPArchive::Release::Label=sagemcom \
     -o APT::FTPArchive::Release::Suite=stable \
     -o APT::FTPArchive::Release::Codename=stable \
     -o 'APT::FTPArchive::Release::Architectures=amd64 arm64 armhf' \
     -o APT::FTPArchive::Release::Components=main \
     release dists/stable > dists/stable/Release
   ```

5. Asserts each `Packages` lists exactly one `Filename:` for its own arch and that `Release` carries
   `Architectures: amd64 arm64 armhf`.
6. Imports `APT_SIGNING_KEY` into a temporary `GNUPGHOME`, signs `Release`:

   ```sh
   gpg --batch --yes --local-user "$KEY_ID" \
     --clearsign -o dists/stable/InRelease dists/stable/Release
   gpg --batch --verify dists/stable/InRelease > /dev/null
   gpg --batch --yes --export "$KEY_ID" > sagemcom-archive-keyring.gpg
   ```

   and removes the `GNUPGHOME` in an `if: always()` step.
7. Writes `.nojekyll`, uploads the Pages artifact and deploys with `actions/deploy-pages@v4`.

## 4. Manual rebuild (recovery only)

CI is the only publish path (`docs/runbooks/release.md`). A manual rebuild exists only to verify a
local copy of the archive; never hand-push `dists/` or `pool/`:

```sh
work=$(mktemp -d)
mkdir -p "$work/pool/main"
cp sagemcom_<ver>_{amd64,arm64,armhf}.deb "$work/pool/main/"
cd "$work"
for arch in amd64 arm64 armhf; do
  mkdir -p "dists/stable/main/binary-$arch"
  apt-ftparchive --arch "$arch" packages pool/main \
    > "dists/stable/main/binary-$arch/Packages"
  gzip -9 -kf "dists/stable/main/binary-$arch/Packages"
done
apt-ftparchive \
  -o APT::FTPArchive::Release::Suite=stable \
  -o APT::FTPArchive::Release::Codename=stable \
  -o 'APT::FTPArchive::Release::Architectures=amd64 arm64 armhf' \
  -o APT::FTPArchive::Release::Components=main \
  release dists/stable > dists/stable/Release
gpg --batch --yes --local-user "$KEY_ID" \
  --clearsign -o dists/stable/InRelease dists/stable/Release
gpg --batch --yes --export "$KEY_ID" > sagemcom-archive-keyring.gpg
```

If the workflow is red, fix the cause (a missing deb, a bad key, a package-list mismatch), bump the
version if the release is already public, and let the next release run the job. Never `--force` a new
index over a published one.

## 5. Key rotation

Each client's deb822 `Signed-By:` pins the installed keyring file, so a new signature with an old
keyring is refused. Rotation therefore needs both halves:

1. Generate a new key and replace the `APT_SIGNING_KEY` secret with its private half. Use a
   passphrase-less key: the workflow runs `gpg --clearsign` without a passphrase prompt.
2. Publish a release so `apt-repo.yml` rebuilds `InRelease` and exports the new
   `sagemcom-archive-keyring.gpg`.
3. Tell every installed client to re-fetch the keyring. Re-running `install.sh` is the supported path;
   it overwrites `/usr/share/keyrings/sagemcom-archive-keyring.gpg`, then `apt-get update` accepts the
   new signature.

A client that runs only `apt upgrade` against a rotated key sees `NO_PUBKEY` / signature errors until
it re-fetches the keyring. That is the intended fail-closed behaviour, not a broken archive.

## 6. Verify

```sh
curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/dists/stable/InRelease \
  | grep -E '^(Suite|Architectures):'
curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/sagemcom-archive-keyring.gpg \
  -o /tmp/sagemcom-keyring.gpg
curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/dists/stable/InRelease \
  -o /tmp/InRelease
gpg --no-default-keyring --keyring /tmp/sagemcom-keyring.gpg --verify /tmp/InRelease
for arch in amd64 arm64 armhf; do
  curl -fsSL "https://mbuckaway.github.io/sagemcom-cli-rs/dists/stable/main/binary-$arch/Packages" \
    | grep -E '^(Package|Version|Architecture|Filename):'
done
```

`gpg --verify` must report a good signature from the archive key.

## 7. Gotchas

| Symptom | Cause | Fix |
|---|---|---|
| `apt-repo.yml` skipped | prerelease tag, or the release was a dispatch | Expected; cut a final `v*` release |
| `gpg --clearsign` fails | `APT_SIGNING_KEY` missing or passphrase-protected | Store a passphrase-less private key |
| `gpg --export` writes an empty keyring | the imported key has no public half, or the key id lookup failed | Check the secret contains a full key pair |
| `E: The repository ... is not signed` | client has an old or missing keyring | Re-run `install.sh` |
| `Filename:` mismatch in a `Packages` file | two versions in `pool/main/` | The archive is rebuilt from scratch each run; check the downloaded debs |
| Pages 404 after a green deploy | Pages or the `github-pages` environment is not enabled | Enable Pages for the repository with GitHub Actions as the source |
| `armhf` client has no candidate | the host is not `armv7`/`armhf`, or the index was not rebuilt | Check `dpkg --print-architecture` and the `binary-armhf/Packages` index |
