# Runbook — cut and verify a `sagemcom-cli-rs` release

**Status:** procedure for `.github/workflows/release.yml`. No tag has been cut and no dry run has
run. The workflow is on `topic/re15-release-and-docs` and must reach `main` before a dispatch can
find it.

**BLOCKING:** the release dry run has not run. The operator must set the variables and secrets below,
generate the minisign keypair and commit `packaging/minisign.pub`, then rehearse. The public key is
absent from the tree, so `integrity`, both round-trip jobs and `promote` fail until it is committed.
No agent may push a release tag.

**Decides:** the operator's step order from "main is ready" to "the published artifact installs",
including the operator-only live acceptance that gates a tag.

**Applies to:** the repo owner/operator. Only the operator may run the live modem test and tag.

**Companions:** `docs/CI-AND-RELEASE.md` §6 (pipeline) and §7 (daemon packaging),
`docs/runbooks/live-acceptance.md` (the disruptive test), `docs/runbooks/daemon-install.md` (the
installed service).

---

## The rules

1. **CI is the only publish path.** Never build an artifact and upload it by hand.
2. **A tag publishes; a dispatch rehearses.** `publish`, both round-trips and `promote` run only
   when the ref starts with `refs/tags/v`.
3. **Never tag a red commit.** `prepare` requires a `Gate success` check-run with conclusion
   `success` on that exact commit.
4. **Never move or delete a published tag.** A published asset is immutable; fix a bad release with
   a new version.
5. **Live acceptance is operator-only and runs before a final tag.** `prepare` fails a **final**
   tag unless `LIVE_ACCEPTANCE_SHA` equals the tagged commit. A prerelease tag (`-rc`, `-beta`) is a
   distribution test and is exempt; `promote` still marks it prerelease.
6. **A green `publish` is not a release.** The release is green only when both round-trips and
   `promote` are green.

---

## 1. The job graph

`prepare` → `build-macos` and `build-linux` (matrix) → `integrity` → `publish` →
`roundtrip-macos` and `roundtrip-deb` (matrix) → `promote`.

| Job | Runner | Needs | Runs for |
|---|---|---|---|
| `prepare` | `ubuntu-24.04` | — | tag and dispatch |
| `build-macos` | `macos-15` | `prepare` | tag and dispatch |
| `build-linux` (`arm64`, `amd64`, `armhf`) | `ubuntu-24.04-arm`, `ubuntu-24.04` | `prepare` | tag and dispatch |
| `integrity` | `ubuntu-24.04` | `prepare`, `build-macos`, `build-linux` | tag and dispatch |
| `publish` | `ubuntu-24.04` | `integrity` | tag only |
| `roundtrip-macos` | `macos-15` | `prepare`, `publish` | tag only |
| `roundtrip-deb` (`arm64`, `amd64`) | `ubuntu-24.04-arm`, `ubuntu-24.04` | `prepare`, `publish` | tag only |
| `promote` | `ubuntu-24.04` | `prepare`, `roundtrip-macos`, `roundtrip-deb` | tag only |

`concurrency: release-<ref_name>` with `cancel-in-progress: false`; a second run for one tag queues.

Two follow-on paths are outside `release.yml`:

- `publish` bumps `Casks/sagemcom.rb` on a tag and opens the `chore/cask-<version>` PR (§9).
- Publishing the release fires `.github/workflows/apt-repo.yml`, which rebuilds the Pages archive
  (§10). A prerelease tag or a dispatch does not trigger it.

## 2. The artifact set

| Artifact | Name |
|---|---|
| macOS installer package | `sagemcom-<version>.pkg` |
| macOS disk image | `sagemcom-<version>.dmg` |
| Debian arm64 | `sagemcom_<deb-version>_arm64.deb` |
| Debian amd64 | `sagemcom_<deb-version>_amd64.deb` |
| Debian armhf | `sagemcom_<deb-version>_armhf.deb` (cross-compiled) |
| Checksums | `SHA256SUMS` |
| Checksum signature | `SHA256SUMS.minisig` |

The `.pkg` is Developer ID-signed with `productsign`, notarized and stapled. It carries:

- `/usr/local/bin/sagemcom` and `/usr/local/bin/sagemcom-daemon`, each signed with
  `codesign --force --options runtime --timestamp` before the package is built;
- `/usr/local/share/sagemcom/packaging/` with `ca.buckaway.sagemcom-daemon.plist.in` and
  `sagemcom-daemon.service.in`;
- `/usr/local/share/doc/sagemcom/` with `LICENSE`, `README.txt` and `daemon.toml.example`.

The `.dmg` holds the signed `.pkg` and `README.txt`; it is signed with
`DEVELOPER_ID_APPLICATION_IDENTITY`, notarized and stapled.

`prepare` derives `pkg_version` (the tag up to the first hyphen), `deb_version` (every hyphen
becomes a dot — the artifact store rewrites `~` to `.`, so the dot form is used for the control
version and the file name alike) and `prerelease`, so no later job parses the tag.

## 3. Set the variables, secrets and the minisign key (once)

| Variable | Value | Used by |
|---|---|---|
| `DEVELOPER_ID_APPLICATION_IDENTITY` | `Developer ID Application: <name> (<TEAM_ID>)` | `codesign` on both binaries and the dmg; grepped in the imported keychain |
| `DEVELOPER_ID_INSTALLER_IDENTITY` | `Developer ID Installer: <name> (<TEAM_ID>)` | `productsign`; grepped in the keychain |
| `APPSTORE_API_KEY_ID` | App Store Connect API key id | `notarytool --key-id` |
| `APPSTORE_API_ISSUER_ID` | App Store Connect issuer uuid (Team key only; leave empty for an Individual key) | `notarytool --issuer`, added only when set |
| `BUILD_IMAGE_UBUNTU` | `ubuntu:22.04@sha256:<64 hex>` exactly | `prepare` asserts it; `build-linux` builds inside it |
| `CARGO_DEB_VERSION` | `x.y.z` | `cargo install --version` |
| `LIVE_ACCEPTANCE_SHA` | the tested commit (§5) | `prepare` on a tag; release notes |
| `APPLE_TEAM_ID` | the team id | reference only; the identity strings already carry it |

| Secret | Content |
|---|---|
| `APPLE_SIGNING_CERTIFICATES_P12` | base64 of one `.p12` holding both Developer ID identities |
| `APPLE_SIGNING_CERTIFICATES_PASSWORD` | the `.p12` export password |
| `APPSTORE_API_PRIVATE_KEY` | the App Store Connect `AuthKey_<id>.p8` contents |
| `MINISIGN_SECRET_KEY` | the minisign secret key file contents |
| `APT_SIGNING_KEY` | the apt-repo GPG private key (ASCII-armored or binary); `apt-repo.yml` imports it, signs `InRelease`, and exports the public keyring |

Set the secrets; no command prints a value.

```sh
base64 -i developer-id.p12 | tr -d '\n' > developer-id.p12.b64
gh secret set APPLE_SIGNING_CERTIFICATES_P12 < developer-id.p12.b64
rm -f developer-id.p12.b64
gh secret set APPLE_SIGNING_CERTIFICATES_PASSWORD   # prompts
gh secret set APPSTORE_API_PRIVATE_KEY < AuthKey_<key-id>.p8
```

Generate the minisign keypair with an empty password (`integrity` runs `minisign -Sm` with no
password flag, so an encrypted key fails the job):

```sh
minisign -G -p packaging/minisign.pub -s "$HOME/.minisign/minisign.key"
gh secret set MINISIGN_SECRET_KEY < "$HOME/.minisign/minisign.key"
```

`$HOME/.minisign/minisign.key` is unencrypted; treat the file and the secret as the same asset and
never print either. Commit the public key through a PR:

```sh
git switch -c topic/release-minisign-key
git add packaging/minisign.pub
git commit -m "chore(release): add the minisign public key"
git push -u origin topic/release-minisign-key
gh pr create --base main --head topic/release-minisign-key \
  --title "chore(release): add the minisign public key" \
  --body "Publishes the release checksum key."
```

Record the public key fingerprint in the release notes, and verify it out of band:

```sh
sha256sum packaging/minisign.pub        # Linux
shasum -a 256 packaging/minisign.pub    # macOS
```

Put that digest in the release notes. A consumer compares it against a copy of
`packaging/minisign.pub` from the repository or from the maintainer, never from the download that
carried the signature: a fingerprint read from the same release proves nothing.

Confirm the sets before going further:

```sh
gh variable list --json name --jq -r '.[].name'
gh secret list --json name --jq -r '.[].name'
```

## 4. Rehearse with a dispatch

`gh workflow run` reads the workflow from the default branch; merge `release.yml` to `main` first.

```sh
git fetch origin main
V=0.1.0
REF=$(git rev-parse origin/main)
gh workflow run release.yml -f version="$V" -f ref="$REF"
gh run list --workflow release.yml --limit 1
gh run watch <run-id>
```

The dispatch runs `prepare`, both builds and `integrity`; it publishes nothing, so the tag-only jobs
are skipped. `prepare` requires `version` == the root `[workspace.package] version`, no member
`version =` line, the commit is an ancestor of `origin/main`, and a green `Gate success` check-run.
A dispatch does not check `LIVE_ACCEPTANCE_SHA`; a **final** tag does. A prerelease tag is exempt.

If a build leg fails on signing, notarization or an Apple credential, the rehearsal has done its
job: fix the cause and dispatch again.

## 5. Run the live acceptance (operator only)

Read `docs/runbooks/live-acceptance.md` first. The test is disruptive; no agent may run it. After it
passes, record the tested commit:

```sh
git fetch origin main
SHA=$(git rev-parse origin/main)
gh variable set LIVE_ACCEPTANCE_SHA --body "$SHA"
gh variable get LIVE_ACCEPTANCE_SHA
```

If `main` moves after the acceptance, the variable is stale and `prepare` refuses the tag. Re-run
the acceptance on the new HEAD. If you decline the disruptive reboot, the release is blocked:
record a `BLOCKING:` line and do not tag.

## 6. Tag

Tag the commit the variable names:

```sh
V=0.1.0
SHA=$(gh variable get LIVE_ACCEPTANCE_SHA)
git fetch origin main
test "$SHA" = "$(git rev-parse origin/main)"
git tag -a "v${V}" -m "sagemcom-cli-rs ${V}" "$SHA"
git push origin "v${V}"
```

If `prepare` fails, nothing is built or published; the log names the failed condition (semver, root
version, a member version, ancestry, the gate check-run, live acceptance, the image pin or
`CARGO_DEB_VERSION`).

## 7. Monitor

```sh
gh run list --workflow release.yml --limit 5
gh run watch <run-id>
gh run view <run-id> --log-failed
```

| Job | Green means |
|---|---|
| `prepare` | tag/version/ancestry/gate/acceptance/pins all hold |
| `build-macos` | arm64 runner; both identities imported; binaries built and signed; pkg built, signed, notarized, stapled, verified; dmg built, signed, notarized, stapled |
| `build-linux` (×3) | native arch; built in the pinned image; glibc ≤ 2.35; lintian clean; payload asserted |
| `integrity` | `SHA256SUMS` covers the five installable artifacts (pkg, dmg, arm64/amd64/armhf debs); the signature verifies |
| `publish` | draft created; every asset uploaded; no asset overwritten; the cask PR opened on a tag |
| `roundtrip-macos` | public download; signature and digest verified; `spctl` accepts the dmg; pkg installed; versions match; daemon service rendered and removed |
| `roundtrip-deb` (×2) | downloaded; signature and digest verified; installed; versions match; unit rendered and removed; purged (no armhf leg) |
| `promote` | draft published; public URLs and all three debs re-fetched and re-verified; `apt-repo.yml` starts |
| `apt-repo` | Pages archive rebuilt for `stable`; all three indices list exactly their package; `InRelease` verifies |

## 8. Verify the published release

```sh
V=0.1.0
gh release view "v${V}" --json tagName,isDraft,isPrerelease,assets \
  | jq -r '.tagName, .isDraft, .isPrerelease, (.assets[].name)'
```

The seven assets must be the pkg, the dmg, the three debs (arm64, amd64, armhf), `SHA256SUMS` and
`SHA256SUMS.minisig`. Also confirm the cask PR and the apt repository:

```sh
V=0.1.0
gh pr list --search "chore/cask-${V}" --state all
curl -fsSL "https://mbuckaway.github.io/sagemcom-cli-rs/dists/stable/InRelease" | head -5
curl -fsSL "https://mbuckaway.github.io/sagemcom-cli-rs/sagemcom-archive-keyring.gpg" \
  -o /tmp/sagemcom-keyring.gpg
curl -fsSL "https://mbuckaway.github.io/sagemcom-cli-rs/dists/stable/InRelease" \
  -o /tmp/InRelease
gpg --no-default-keyring --keyring /tmp/sagemcom-keyring.gpg --verify /tmp/InRelease
```

If `InRelease` is missing, the release was a prerelease or `apt-repo.yml` is red; do not hand-publish
the archive.

Verify as a consumer over the public URLs:

```sh
V=0.1.0
cd "$(mktemp -d)"
base="https://github.com/mbuckaway/sagemcom-cli-rs/releases/download/v${V}"
curl -fsSL -o SHA256SUMS "$base/SHA256SUMS"
curl -fsSL -o SHA256SUMS.minisig "$base/SHA256SUMS.minisig"
minisign -Vm SHA256SUMS -P "$(tail -n1 /path/to/repo/packaging/minisign.pub)"
artifact="sagemcom_${V}_amd64.deb"
grep -F " $artifact" SHA256SUMS > one.sha256
curl -fsSL -o "$artifact" "$base/$artifact"
sha256sum -c one.sha256
```

On macOS, repeat the round-trip checks: verify the dmg digest, `spctl --assess --type open
--context context:primary-signature`, attach the dmg, `pkgutil --check-signature`, `spctl --assess
--type install`, install, and check both `--version` lines. On Linux, install the matching `.deb`,
check the versions, and confirm `dpkg -L sagemcom` lists both binaries and the templates.

The release notes carry `live acceptance: LIVE_ACCEPTANCE_SHA=<sha>`; the tag is the release title.

## 9. Publish the Homebrew cask

The cask lives at `Casks/sagemcom.rb` in this repository, not in a separate `homebrew-` tap. Because
the repository lacks the `homebrew-` prefix, the tap takes two arguments:

```sh
brew tap mbuckaway/sagemcom-cli-rs https://github.com/mbuckaway/sagemcom-cli-rs
brew install --cask sagemcom
```

The auto-tapping form is equivalent: `brew install --cask mbuckaway/sagemcom-cli-rs/sagemcom`.
Homebrew 7 refuses a third-party cask from an untrusted tap, so the consumer runs once:

```sh
brew trust mbuckaway/sagemcom-cli-rs
```

`publish` in `release.yml` does the version bump on a tag: it reads the pkg digest from `SHA256SUMS`,
rewrites `version` and `sha256` in `Casks/sagemcom.rb`, pushes `chore/cask-<version>`, and opens a PR.
An unchanged cask is a no-op; a pkg with no rewritable cask fails the job, so a release cannot publish
without a matching cask.

To do it by hand (repairing a missed bump), edit the two lines and open a PR:

```sh
V=0.1.0
sha=$(awk -v name="sagemcom-${V}.pkg" '$2 == name { print $1 }' dist/SHA256SUMS)
# set: version "<V>" and sha256 "<sha>"
brew style Casks/sagemcom.rb
```

`brew style` and `brew audit` are the gate (`gate.yml` job `cask`, `CI-AND-RELEASE.md` §4.10). The
audit runs offline from a temporary trusted tap because the release asset does not exist before the
tag. Users update with `brew upgrade --cask sagemcom` (`docs/runbooks/updating.md`).

The full cask procedure, including the Homebrew 7 trust behaviour, is in the agents repo:
`${HOME}/.agents/runbooks/brew-cask-apt-repo.md`.

## 10. Publish the Linux apt repo

A **published, non-prerelease** `v*` release triggers `.github/workflows/apt-repo.yml`, which rebuilds
the apt archive on GitHub Pages (`https://mbuckaway.github.io/sagemcom-cli-rs/`). A prerelease tag
(a `-` in the version) or a dispatch rehearsal does not move `stable`.

The job downloads `sagemcom_<deb_version>_{amd64,arm64,armhf}.deb` from the release and builds a flat
archive:

```sh
mkdir -p pages/pool/main
cp sagemcom_<ver>_{amd64,arm64,armhf}.deb pages/pool/main/
cd pages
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
gpg --batch --export "$KEY_ID" > sagemcom-archive-keyring.gpg
```

The private key is `APT_SIGNING_KEY`, imported into a temporary `GNUPGHOME` and removed in an
`if: always()` step. The public keyring is exported into the Pages root, never committed. The archive
is deployed with `actions/deploy-pages@v4`; the `github-pages` environment and Pages must be enabled.

Consumers run `curl -fsSL https://mbuckaway.github.io/sagemcom-cli-rs/install.sh | bash`, which adds
the keyring and the deb822 source, then installs. After that, updates are plain apt:
`sudo apt update && sudo apt upgrade sagemcom` (`docs/runbooks/updating.md`).

**Key rotation.** Replace `APT_SIGNING_KEY` with the new private key, then tell every installed client
to re-fetch the keyring: each client's `Signed-By` pins the installed file, so a new signature with an
old keyring is refused. The rotation procedure and the archive layout are in
`docs/runbooks/apt-repo.md` and `${HOME}/.agents/runbooks/brew-cask-apt-repo.md`.

## 11. Rollback

A rollback is forward-only.

1. **Stop installs.** Draft or delete the release object. Do not delete or move the tag.
2. **Fix on `main`** through a PR. Never hot-edit a tagged commit.
3. **Bump and re-tag.** New patch version, new tag, new run; the old artifacts stay as evidence.
4. **Hosts.** macOS: `sagemcom-daemon uninstall`, `sudo pkgutil --forget com.mbuckaway.sagemcom`,
   remove `/usr/local/bin/sagemcom`, `/usr/local/bin/sagemcom-daemon`,
   `/usr/local/share/sagemcom` and `/usr/local/share/doc/sagemcom`, then install the previous pkg.
   Linux: `sudo apt-mark hold sagemcom`, install the previous deb with `--allow-downgrades`, then
   `sudo apt-mark unhold sagemcom`.

## 12. Report

Record the tag, commit and `LIVE_ACCEPTANCE_SHA`; the run id and every job status; the asset list
with sizes and the `SHA256SUMS` digest; the public re-verification result; the cask PR number; the
`apt-repo` run and the `InRelease` verification; and the operator install results per platform. If a
required job was skipped or the acceptance was not recorded, say so plainly.

## 13. Gotchas

| Symptom | Cause | Action |
|---|---|---|
| `gh workflow run release.yml` reports no such workflow | `release.yml` is not on the default branch | Merge the PR, then dispatch |
| `integrity` fails on `packaging/minisign.pub` | the public key is not committed | Generate the keypair, commit the public key, re-run |
| `integrity` fails in `minisign -Sm` | the secret key has a password | Regenerate with an empty password and reset the secret |
| `prepare` fails on semver or the root version | bad tag, or the tag != workspace version | Bump through a PR, then cut a valid tag |
| `prepare` fails on a member version | a member has a literal `version =` | Use `version.workspace = true` |
| `prepare` fails on ancestry | the tag commit is not on `origin/main` | Merge first, tag `origin/main` |
| `prepare` fails on the gate check | the commit never ran the gate, or the context name changed | Check `gh api repos/<o>/<r>/commits/<sha>/check-runs` |
| `prepare` fails on live acceptance | the variable is missing or `main` moved | Re-run `live-acceptance.md`, then set the variable |
| `build-macos` fails at `security find-identity` | an identity string does not match the certificate | Fix the two `DEVELOPER_ID_*` variables |
| `build-linux` fails the glibc assert | the image drifted, or a dependency raised the floor | Rebuild in the pinned image; if the floor moves, change `Depends:` and this file together |
| `publish` refuses to overwrite | the asset exists with different bytes | The version is immutable; bump it |
| a round-trip job is red | install, signature or digest problem | Do not promote; fix and re-run, or cut a new version |
| the macOS runner is x86 | wrong label | The `uname -m` assert fails; fix the label |
| `brew audit` cannot find the cask | a cask path was passed directly | Copy the cask into a temporary tap and `brew trust` it (`CI-AND-RELEASE.md` §4.10) |
| cask PR missing after a release | the pkg was absent, or the cask was already current | Check the `publish` log; bump or repair `Casks/sagemcom.rb` by hand and open the PR |
| `apt-repo` red on `gpg --clearsign` | `APT_SIGNING_KEY` missing, wrong, or passphrase-protected | Store the private key and use a passphrase-less key |
| `apt-get update` on a client says `NO_PUBKEY` | the client has the old keyring after a rotation | Re-run `install.sh`, or re-fetch `sagemcom-archive-keyring.gpg` |
| `armhf` build fails at link | the cross linker or target was not installed | Keep `gcc-arm-linux-gnueabihf` and `rustup target add armv7-unknown-linux-gnueabihf` in the pinned image |

## 14. Checklist

- [ ] `release.yml` and `apt-repo.yml` are on `main`, and `packaging/minisign.pub` is committed.
- [ ] All variables and secrets are set, including `APT_SIGNING_KEY`; Pages and the `github-pages`
      environment exist.
- [ ] The `cask` gate is green when `Casks/` changed (`brew style` + `brew audit`).
- [ ] The signing jobs are protected: a GitHub environment with required reviewers, or dispatch
  restricted to named people.
- [ ] The rehearsal dispatch is green (`prepare`, both builds, `integrity`).
- [ ] The gate is green on `origin/main` HEAD under `Gate success`.
- [ ] The version was bumped by a merged PR; every member inherits.
- [ ] Live acceptance is recorded and `LIVE_ACCEPTANCE_SHA` equals the tag commit.
- [ ] The tag was created on the accepted SHA, pushed once, never moved.
- [ ] `prepare`, both builds, `integrity` and `publish` are green.
- [ ] Both round-trips are green, including the daemon negative case.
- [ ] `promote` is green and the public signature and digest re-verified.
- [ ] The cask PR (`chore/cask-<version>`) is open or merged and records the published pkg digest.
- [ ] `apt-repo.yml` is green; `dists/stable/InRelease` verifies and lists `amd64 arm64 armhf`.
- [ ] The operator install smoke passed on macOS and Linux arm64/amd64; armhf is digest-verified but
      not installed by CI.

## 15. Keeping this file true

This runbook changes in the same PR as `release.yml`, `apt-repo.yml`, `Casks/sagemcom.rb`, the
variable/secret set, the artifact names, or `docs/CI-AND-RELEASE.md` §6. The live-acceptance step
never moves into CI.
