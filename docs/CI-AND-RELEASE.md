# CI-AND-RELEASE.md — the gate, the pipeline, and the packaging

Status: **the gate contract plus the current-tree record.** `Cargo.toml`, `crates/`, `scripts/`,
`docs/runbooks/` and all three workflows exist. `.github/workflows/gate.yml` runs ten jobs (`lint`,
`docs`, `unit`, `coverage`, `secret-scan`, `supply-chain`, `msrv`, `drift`, `cask`, `installer`) plus
`gate-success`.
`.github/workflows/kani.yml` and `.github/workflows/release.yml` are committed, and
`scripts/validate-rust.sh` exists. Every workflow, job, context, label, secret and command below
describes the committed tree. Where this document and a committed workflow disagree, the workflow
file wins and this document is corrected in the same PR.

Authority: `ARCHITECTURE.md` (crates, deployment, ADR-001…ADR-010), `DESIGN.md` (manifests, daemon,
control plane, testing), `PARITY.md` (cutover gate and the test names the gate must carry), `PINS.md`
(oracle pins), and the vendored `CODINGSTANDARDS-RUST.md` (RS-1…RS-24). Where this document and a
workflow file disagree, **the workflow file wins** and the difference is reconciled in the same PR.
Where this document and a design document disagree, the disagreement is recorded in §13, not hidden.

Audience: the implementer who writes `gate.yml` and `release.yml`; the operator who cuts a release;
the reviewer who checks that a required context measures something.

---

## 1. Invariants

These are non-negotiables. A PR that weakens one is rejected on sight.

1. **`main` is PR-only.** No direct push, no force-push. Work on `topic/*`; squash-merge; delete the
   branch. The only commit that is ever tagged is a merge commit already on `origin/main`.
2. **The gate is the merge gate.** The required status context is exactly the aggregator job name
   `Gate success` (§5). There is no second, softer gate behind it, and no required context that a
   skipped job can satisfy.
3. **A green check with nothing run is a failure.** The `unit` and `coverage` jobs assert a
   non-zero test count before running; `secret-scan`, `drift` and the remaining jobs fail closed on
   their own missing inputs, and the aggregator fails on `skipped` and `cancelled` as well as
   `failure`. Trigger-level `paths:`/`paths-ignore:` filters are banned: they can prevent a required
   context from being created at all.
4. **Never tag a red commit.** The release guard asserts that the tag's commit is an ancestor of
   `origin/main` and that the full gate is green on that commit.
5. **CI is the only publish path.** No hand-run `cargo build` uploaded as a release asset, no
   `gh release upload` by hand, no manual `.deb` PUT. A manual path exists only as a documented,
   owner-approved exception; there is none today.
6. **Never skip, lower, or exclude a test to pass.** No `#[ignore]`, no `required-features` on a
   test, no `autotests = false`, no coverage exclusion beyond `src/main.rs`, no coverage-floor edit in
   a release PR.
7. **No agent may reboot the modem.** The live reboot acceptance test is operator-only and outside
   CI (§8). Agent-run tests mock the reboot. This is the hard rule in `AGENTS.md`, plan Decision 8,
   `ARCHITECTURE.md` C1, and `DESIGN.md` §15.4.

---

## 2. Platforms, runners, and pinned tools

### 2.1 Target matrix

| Platform | Triple | Artifact |
|---|---|---|
| macOS, Apple Silicon only | `aarch64-apple-darwin` | `.pkg`, `.dmg` |
| Linux arm64 | `aarch64-unknown-linux-gnu` | `.deb` (`arm64`) |
| Linux x86_64 | `x86_64-unknown-linux-gnu` | `.deb` (`amd64`) |
| Linux armhf (32-bit ARMv7) | `armv7-unknown-linux-gnueabihf` | `.deb` (`armhf`), cross-compiled |

No Windows code path, no macOS Intel artifact, no universal binary. `ARCHITECTURE.md` C5 fixes the
platforms; the payload binaries are arm64-only on macOS, so an Intel Mac cannot run them and the
README states the support boundary. The three Linux architectures are the apt repository's `amd64`,
`arm64` and `armhf`; no GitHub-hosted runner is armhf, so that leg is cross-compiled in the same
digest-pinned image (see §6.4).

### 2.2 Runner labels (GitHub-hosted)

| Use | Label | Assertion before any build |
|---|---|---|
| Gate, guards, integrity, publish, promote | `ubuntu-24.04` | — (no build) |
| macOS package and round-trip | `macos-15` | `test "$(uname -m)" = arm64` |
| Linux x86 `.deb` | `ubuntu-24.04` | `dpkg --print-architecture` = `amd64` |
| Linux arm64 `.deb` | `ubuntu-24.04-arm` | `dpkg --print-architecture` = `arm64` |
| Linux armhf `.deb` | `ubuntu-24.04` | cross-build in the pinned image; no native assert |

Rules:

- Never `ubuntu-latest`, `macos-latest`, or any floating label. Never bare `self-hosted`.
- `macos-15` is the Apple-Silicon image on a public repository (`docs/GROUND.md` records this repo as
  public). The job asserts `uname -m = arm64` and fails loudly if the label resolves to an Intel
  image, so a visibility or label change cannot silently ship x86 bytes. An x86 build that reaches
  `pkgbuild` is a broken release, not a slow one. GitHub retired `macos-14` on 2026-11-02.
- **OPEN:** confirm that the `ubuntu-24.04-arm` GitHub-hosted label is enabled for this account
  before the first release. If it is not, the fallback is a self-hosted runner declaring the full set
  `[self-hosted, linux, ARM64]`. The job id, commands and assertions do not change.
- No matrix `include:` entry may carry a floating image tag.
- `armhf` is cross-compiled on `ubuntu-24.04` with `gcc-arm-linux-gnueabihf` inside the pinned image.
  It is not a native runner and has no round-trip job; do not fake one with `--platform`.

### 2.3 Pinned tools

Versions are the ones verified in the vendored `CODINGSTANDARDS-RUST.md` tool table (checked
2026-11-05) plus the gate precedent in `rivercrossing-rs`. A version change is its own PR and updates
this table in the same PR.

| Tool | Pin | Source |
|---|---|---|
| Rust channel | `1.100.1` (pinned by `rust-toolchain.toml`), components `rustfmt`, `clippy`; `llvm-tools` installed by the coverage job | RS toolchain rule; `rust-toolchain.toml` |
| Rust MSRV | `1.88` (`rust-version` in `[workspace.package]`) | `DESIGN.md` §2 |
| Dated nightly (coverage) | `nightly-2026-11-05` | vendored tool table, Trial T0 |
| `cargo-nextest` | `0.9.152` | vendored tool table; matches `gate.yml` |
| `cargo-llvm-cov` | `0.9.2` | vendored tool table; matches `gate.yml` |
| `cargo-hack` | `0.6.46` | vendored tool table |
| `cargo-deny` | `0.22.0` | vendored tool table; matches `gate.yml` |
| `cargo-machete` | `0.10.1` | vendored tool table; matches `gate.yml` |
| `cargo-audit` | `0.23.0` | vendored tool table; matches `gate.yml` |
| `kani-verifier` | `0.68.0` | vendored tool table; matches `kani.yml` |
| `gitleaks` | `8.30.1` | `rivercrossing-rs` gate precedent; matches `gate.yml` |
| `jq` | `1.7` | runner image (1.7.1 on `ubuntu-24.04`); no job installs it |
| `minisign` | distro package (`0.11` on Ubuntu 24.04, `2.x` via Homebrew) | `OPEN: record the exact minisign version at the first release in this table` |
| `cargo-deb` | `vars.CARGO_DEB_VERSION`, semver-asserted by `prepare` | `OPEN: choose the version and record it here` |
| Linux build image | `vars.BUILD_IMAGE_UBUNTU` = `ubuntu:22.04@sha256:<64 hex>` | `OPEN: record the digest; the guard rejects a tag without a digest` |

Install tool versions explicitly (`cargo install --locked --version` or the pinned install action).
A floating `cargo install cargo-nextest` is the same defect as `ubuntu-latest`.

---

## 3. Workflow inventory

Four workflows. Only `gate.yml` is a required context.

| Workflow | Path | Trigger | Jobs (in order) | Runner | Required context |
|---|---|---|---|---|---|
| Gate | `.github/workflows/gate.yml` | `pull_request`, `push: branches: [main]`, `workflow_dispatch` | `lint` → `docs` → `unit` → `coverage` → `secret-scan` → `supply-chain` → `msrv` → `drift` → `cask` → `installer` → **`gate-success`** | `ubuntu-24.04`, `macos-15` (`cask`) | **`Gate success`** (job id `gate-success`) |
| Kani | `.github/workflows/kani.yml` | `schedule` (weekly), `workflow_dispatch` | `kani` | `ubuntu-24.04` | no (scheduled lane) |
| Release | `.github/workflows/release.yml` | `push: tags: ["v*"]`, `workflow_dispatch` (inputs `version`, `ref`) | `prepare` → `build-macos` → `build-linux` (matrix) → `integrity` → `publish` → `roundtrip-macos` → `roundtrip-deb` (matrix) → `promote` | see §6 | no (release jobs are not required contexts) |
| Apt repository | `.github/workflows/apt-repo.yml` | `release: types: [published]` | `publish` | `ubuntu-24.04` | no (post-publish Pages deployment) |

Notes that prevent a false green:

- The gate has **no** trigger-level `paths:` filter. A docs-only PR runs the full gate; that is
  cheaper than a required context that never appears.
- `gate-success` runs `if: always()` and `needs:` every other gate job. It fails if any needed job is
  `failure`, `skipped` or `cancelled`; it passes only when all are `success`.
- The committed `gate.yml` has ten gate jobs: `lint`, `docs`, `unit`, `coverage`, `secret-scan`,
  `supply-chain`, `msrv`, `drift`, `cask` and `installer`. Each one is a required dependency of
  `gate-success`.
- `cask` runs on `macos-15` and only when `Casks/` changes; it runs `brew style` and an offline
  `brew audit` of the cask from a temporary trusted tap (§4.10).
- Kani is a scheduled lane, not a merge gate (`DESIGN.md` §15.2). Adding it to the required
  contexts would make a weekly-only check a merge blocker; do not. `.github/workflows/kani.yml` runs
  weekly (`cron: '17 4 * * 1'`) and on `workflow_dispatch`, and it verifies
  `cargo kani -p sagemcom-daemon`. It is not a required context.
- The release workflow has no aggregator and no required context. A release is green only when
  `promote` (which needs `roundtrip-macos` and `roundtrip-deb`) is green — a green `publish` is not
  a release, for the same reason a green `deploy` is not proof in `rules/runner-fleet.md`.

### 3.1 `gate-success` shape

```yaml
gate-success:
  name: Gate success
  if: always()
  needs: [lint, docs, unit, coverage, secret-scan, supply-chain, msrv, drift, cask, installer]
  runs-on: ubuntu-24.04
  env:
    NEEDS: ${{ toJSON(needs) }}
  steps:
    - name: Assert every gate job succeeded
      run: |
        if echo "$NEEDS" | jq -e 'length == 10 and all(.[]; .result == "success")'; then
          echo 'all 10 gate jobs succeeded'
        else
          echo 'a gate job did not succeed; refusing to report green' >&2
          printf '%s\n' "$NEEDS" >&2
          exit 1
        fi
```

The check asserts `length == 10` and that every result is `success`, over `toJSON(needs)`. A new job
added to `needs:` without raising the count fails the aggregator until the count is updated.

---

## 4. The gate — ordered steps

Each numbered group is one job in `gate.yml`. The committed workflow has all ten gate jobs named
below plus `gate-success`. Every command runs from the workspace root. Every command that accepts
`--locked` uses it. `cargo audit` rejects the flag, and `cargo machete` does not take it. The order is
the order of feedback, not a dependency chain; jobs may run in parallel except where `needs:` is
shown.

### 4.1 `secret-scan`

```sh
workdir="$RUNNER_TEMP/gitleaks"
mkdir -p "$workdir"
base='https://github.com/gitleaks/gitleaks/releases/download/v8.30.1'
curl -fsSL -o "$workdir/gitleaks_8.30.1_linux_x64.tar.gz" \
  "$base/gitleaks_8.30.1_linux_x64.tar.gz"
curl -fsSL -o "$workdir/gitleaks_8.30.1_checksums.txt" \
  "$base/gitleaks_8.30.1_checksums.txt"
cd "$workdir" || exit 1
grep -F 'gitleaks_8.30.1_linux_x64.tar.gz' \
  gitleaks_8.30.1_checksums.txt | sha256sum -c -
tar -xzf gitleaks_8.30.1_linux_x64.tar.gz gitleaks
sudo install -m 0755 gitleaks /usr/local/bin/gitleaks
cd "$GITHUB_WORKSPACE"
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
```

Checkout uses `fetch-depth: 0` so the scan covers history, not only `HEAD`. The install downloads the
pinned tarball and checks it against the published checksums file before it installs the binary.
`.gitleaks.toml` exists (`title = "sagemcom-cli-rs"`, `useDefault = true`). A finding is a failure;
never add a baseline entry to clear a real secret — rotate it.

### 4.2 `lint`

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
if grep -RIn --exclude-dir=target -E 'operator_live_reboot|live_reboot' crates/; then
  echo 'live-reboot identifier found under crates/; PARITY.md §8 item 10 forbids it' >&2
  exit 1
else
  status=$?
  if [ "$status" -ne 1 ]; then
    echo "live-reboot grep failed with status $status" >&2
    exit "$status"
  fi
fi
```

`--keep-going` reports every crate's lint in one run. The workspace lint block is the one in
`CODINGSTANDARDS-RUST.md` (`unsafe_code`, `unwrap_used`, `expect_used`, `panic`, `todo`,
`unimplemented`, `indexing_slicing`, `print_stdout`, `print_stderr`, `dbg_macro`, …). `-D warnings`
turns any unfulfilled `#[expect]` into a failure, which is the point. The last step is a fail-closed
live-reboot guard: grep status 0 (a match) fails, status 1 (no match) passes, and any other status
also fails.

Do **not** set `CARGO_BUILD_WARNINGS=deny`: it exists only on Cargo ≥ 1.97 and this workspace's MSRV
is 1.88, where it silently no-ops (`rules/porting-python-to-rust.md` §8).

### 4.3 `docs`

```sh
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --doc --workspace --locked
```

A broken intra-doc link is a failure; a failing doctest is a failure.

### 4.4 `unit`

```sh
cargo nextest list -P unit --locked --message-format json > "$RUNNER_TEMP/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "$RUNNER_TEMP/unit-list.json"
cargo nextest run -P unit --locked --no-fail-fast
```

`.config/nextest.toml` must define `[profile.unit]` with an explicit filter and a default profile
that selects nothing (RS "test categories"). A typo in the profile filter therefore produces a zero
count and a red job, not a green empty run.

The `unit` gate job runs the **unit** category only. The coverage job also instruments the
functional suite, because the CLI dispatch and handlers are `kind(test)` tests, so one merged
report measures them without excluding code. The other suites are scheduled in §4.9.

### 4.5 `coverage` (90 % line **and** 90 % branch)

```sh
cargo llvm-cov clean --workspace
cargo llvm-cov nextest --no-report -P unit --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo llvm-cov nextest --no-report -P functional --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo llvm-cov report --branch --json \
  --ignore-filename-regex 'src/main\.rs$' \
  --output-path target/llvm-cov.json
jq -e '.data[0].totals.lines.percent   >= 90
   and .data[0].totals.branches.percent >= 90
   and .data[0].totals.branches.count > 0' target/llvm-cov.json
```

The job sets `RUSTUP_TOOLCHAIN: nightly-2026-11-05` and installs that toolchain with the `llvm-tools`
component, so every `cargo llvm-cov` call uses the dated nightly.

Rules:

- `--ignore-filename-regex 'src/main\.rs$'` is the **only** exclusion. `src/main.rs` is a thin shell
  (`DESIGN.md` §1). A second exclusion is a reviewed change to this document first, and a `BLOCKING:`
  in the PR until the owner approves it.
- The non-zero test count from `unit` also governs coverage: `cargo llvm-cov nextest -P unit` with
  zero tests reports 100 % of nothing. The `unit` job's count assert is what makes the number mean
  something; do not merge the two jobs into one without keeping the assert. The report must also
  carry a non-zero `branches.count`, asserted above.
- Branch coverage needs the dated nightly. Stable only is not acceptable: a line-only floor is the
  defect the 90/90 rule exists to prevent.
- `cargo-llvm-cov 0.9.2` may not expose a branch fail-under flag; the `jq` assert above is the
  portable form and is not optional. If a later version gains `--fail-under-branches`, use it **in
  addition**, never instead.
- The coverage job never edits the floor in a release PR. The floor lives here and in
  `scripts/validate-rust.sh`; changing it is its own PR with a recorded reason.

### 4.6 `supply-chain`

```sh
cargo deny --locked --config deny.toml check
cargo audit
cargo machete
```

- `cargo deny` reads the committed `deny.toml` with every key written out (`CODINGSTANDARDS-RUST.md`
  supply-chain block). Its exit code is a bitset: 1 advisories, 2 bans, 4 licences, 8 sources. A
  `deny.toml` `skip` entry needs a reason; a ban on a transitive dependency is a `skip`, not a red
  gate.
- `cargo machete` runs **without** `--with-metadata` (the flag may modify `Cargo.lock`).
- `cargo audit` is required by the vendored standard. It runs without `--locked`, because
  cargo-audit 0.23 rejects the flag. Network access to the RustSec database is expected; a network
  failure is a red job, not a skip.

### 4.7 `msrv`

```sh
cargo hack check --rust-version --workspace --all-targets --locked
```

Never `--ignore-private`: the three crates are internal, and that flag would skip all of them. The
MSRV is the `rust-version` of `[workspace.package]` (1.88 per `DESIGN.md` §2); `cargo-hack` installs
that toolchain on first use.

### 4.8 `drift`

The job installs `cargo-nextest@0.9.152` with the pinned install action, then runs:

```sh
bash scripts/fixtures-verify.sh
bash scripts/parity-tests-verify.sh --check
if grep -RIn --exclude-dir=target -E '#\[[[:space:]]*ignore\b|autotests *= *false|required-features *=' crates/; then
  echo 'skip marker found under crates/; the gate does not accept a skipped test' >&2
  exit 1
else
  status=$?
  if [ "$status" -ne 1 ]; then
    echo "no-skip guard grep failed with status $status" >&2
    exit "$status"
  fi
fi
```

| Gate | Command | What it proves |
|---|---|---|
| Fixture integrity | `bash scripts/fixtures-verify.sh` | Every committed fixture's SHA-256 matches `fixtures/python-sagemcom-api/manifest.json`, and the manifest's recorded oracle pins equal `docs/PINS.md` |
| Parity-test presence | `bash scripts/parity-tests-verify.sh --check` | Every test named by a `match`/`fixed` row in `docs/PARITY.md` exists in `cargo nextest list -P <profile>`; `unverified` rows are counted and reported, not enforced |
| No skips | fail-closed `grep` over `crates/` (see the command block) | No test is removed from the run while the run still passes |

`ids-drift` and a generated registry do not apply: this repo has no UI control-name registry and no
generated artifact other than the fixture manifest. That absence is stated so a reader does not
hunt for a gate that was never meant to exist.

`manifest.json` records all 90 fixtures (11 oracle + 78 synthesized + 1 live-readonly;
`PARITY.md` §5.1, §8 item 2), so the script verifies them offline. A new fixture must land with its
manifest entry in the same PR. The committed `drift` job runs both scripts in CI.

`scripts/parity-tests-verify.sh --check` reads the row's declared profile from `docs/PARITY.md`, so a
`match`/`fixed` row whose test is absent from `cargo nextest list -P <profile>` is a red check.

### 4.9 Suites outside the merge gate

The vendored Rust standard fixes the schedule: unit in every CI sweep; integration and scaling never
in CI; functional by hand. The merge gate is **unit-only**, and functional/integration are local
release gates; `DESIGN.md` §15.3 now states the same schedule (the former conflict is resolved in
§13). No test is silently dropped:

| Profile | Where it runs | Command |
|---|---|---|
| `unit` | merge gate, `coverage` | `cargo nextest run -P unit --locked` |
| `functional` | merge gate in `coverage`, and release gate run locally by the operator or an agent (fake modem, no hardware) | `cargo nextest run -P functional --locked --no-fail-fast` |
| `integration` | release gate, run locally (real UDS/loopback, no modem) | `cargo nextest run -P integration --locked --no-fail-fast` |
| `smoke` | operator only, live hardware; never CI | `cargo nextest run -P smoke --locked` — the profile is `kind(test)`, the same functional/integration set; no operator live test exists |

"Release gate" means the pre-tag checklist in `docs/runbooks/release.md` requires the functional and
integration suites green on the candidate SHA. It does not mean a GitHub Actions job. The owner
decision is recorded in §13: the `unit` job is unit-only, and the `coverage` job instruments the
functional profile into the same report. `DESIGN.md` §15.3 now agrees. A later standalone integration
job would be a new job plus this table — not a silent edit. The standalone `integration` and
`functional` nextest runs are local release gates and are recorded in the PR body. The CI merge gate
remains the `unit` job plus `coverage`.

### 4.10 `cask`

The Homebrew cask is Ruby, so its check needs `macos-15` and Homebrew. The job runs only when
`Casks/` changed in the PR (or when the base SHA is unavailable); a docs-only or Rust-only PR pays
nothing for it.

```sh
brew style Casks/sagemcom.rb
tap="mbuckaway/sagemcom-cli-rs"
brew tap-new --no-git "$tap"
tapdir="$(brew --repository "$tap")"
mkdir -p "$tapdir/Casks"
cp Casks/sagemcom.rb "$tapdir/Casks/"
if brew help trust >/dev/null 2>&1; then brew trust "$tap"; fi
brew audit --cask "$tap/sagemcom"
```

`brew style` is the hard gate. `brew audit` runs **offline** from a temporary tap: Homebrew 7 refuses
a cask path, loads a third-party cask only from a trusted tap, and has no `--no-signing`/`--github`
flag, while the release asset does not exist before a tag. The audit therefore checks the formula and
its metadata, not the URL contents. A cask change that fails either command is a red gate; never
land a cask edit with the check skipped.

### 4.11 `installer`

`scripts/install.sh` is the Linux one-shot installer. The job proves the script parses and that its
two modes behave: `--help` exits 0, and `--dry-run` prints the documented apt flow without changing
the host. On a Linux runner it also shadows `uname` to prove the macOS refusal prints the Homebrew
message and exits 0; on a non-Linux kernel the dry-run cannot be exercised, so the job falls back to
`bash -n` and `--help`.

```sh
bash -n scripts/install.sh
./scripts/install.sh --help
./scripts/install.sh --dry-run   # DRY RUN: nothing is installed. + the apt commands
```

---

## 5. Required contexts and branch protection

Exactly one required context:

| Context string | Workflow | Job id | Job `name:` |
|---|---|---|---|
| `Gate success` | `Gate` (`.github/workflows/gate.yml`) | `gate-success` | `Gate success` |

The protection rule matches the **string**, not the file. Renaming the job or the workflow without
updating branch protection is how a required check stops being required: GitHub keeps waiting for a
context that will never be created, and no PR can merge. Branch protection is currently unset on
`main`. Turning it on is an operator action, run once after the first gate run has produced the
context. The rule:

- `main` requires a pull request, zero approving reviews (owner is the only reviewer today),
  squash-merge only, delete-branch-after-merge, and the status check `Gate success` with
  `strict: true` (branch must be up to date).
- Protection applies to administrators too (`enforce_admins: true`), so no direct push can bypass the
  gate; the owner can relax the setting through the API if an emergency bypass is ever needed.
- Apply the protection **after** the first gate run has produced the context. Enabling a required
  check for a context that does not exist yet blocks every PR.
- Never add a second required context without adding it to `gate-success`'s `needs:` and raising
  its `length == 10` count. Never mark `gate-success` itself optional.

`gh` form (run by the repo owner once, after the first gate run):

```sh
gh api -X PUT "repos/mbuckaway/sagemcom-cli-rs/branches/main/protection" --input - <<'JSON'
{
  "required_status_checks": { "strict": true, "contexts": ["Gate success"] },
  "enforce_admins": true,
  "required_pull_request_reviews": { "required_approving_review_count": 0 },
  "restrictions": null
}
JSON
```

### 5.1 Forgejo portability

`gate.yml` is written in GitHub-compatible YAML and is portable. When a Forgejo mirror exists:

- `.forgejo/workflows/` is read first, then `.github/workflows/`.
- Replace runner labels with the forge's declared sets: `[linux, ARM64, light]` for the gate,
  `[self-hosted, ARM64, linux, fleet]` for heavy builds. A job requesting bare `self-hosted` never
  matches a runner declaring only `[linux, ARM64, light]` and queues forever.
- `actions/upload-artifact@v4` fails on this forge; use v3 or the Forgejo-patched v4. Release assets
  go through `tea`, never CI artifacts (artifacts are not shareable across runs).
- `gh release` becomes `tea releases create` + `tea releases assets create`; the guard logic is
  unchanged.
- Never name a secret with the reserved `FORGEJO_` prefix; Forgejo never delivers such a name.
- The `ubuntu-24.04-arm` arm64 leg becomes a real ARM64 runner; a Docker `--platform` flag is not a
  substitute for the native architecture.

---

## 6. The release pipeline

### 6.1 Triggers

```yaml
on:
  push:
    tags: ["v*"]
  workflow_dispatch:
    inputs:
      version:
        description: "Version to rehearse, e.g. 0.1.0"
        required: true
      ref:
        description: "Commit on main to rehearse"
        required: true
```

- A tag push publishes.
- A dispatch **rehearses**: it requires `version` and `ref`, asserts the root version equals the
  input and `ref` is on `main`, builds and signs every artifact, and **publishes nothing**. The
  install round-trips are tag-only, so a dispatch proves the builds and `integrity`, not installation.
  The `publish`, `promote` and round-trip jobs are gated on `startsWith(github.ref, 'refs/tags/v')`.
  A dispatch run is not a release and leaves no version record.
- `concurrency: { group: "release-${{ github.ref_name }}", cancel-in-progress: false }` — a re-run of
  the same tag must queue, never race.

### 6.2 Version source and the tag guard (`prepare`, `ubuntu-24.04`)

The version source is the **root** `[workspace.package] version` (`DESIGN.md` §2). A member crate
carries `version.workspace = true`; reading a leaf crate yields the literal `true` or nothing, which
is why the guard reads the root.

```sh
if [ "${GITHUB_REF_TYPE}" = "tag" ]; then
  tag="${GITHUB_REF_NAME#v}"
  commit="${GITHUB_SHA}"
else
  tag="$INPUT_VERSION"
  commit="$(git rev-parse --verify "${INPUT_REF}^{commit}")"
fi

# The guard never fetches, so give it the remote main ref first.
git fetch --no-tags origin main:refs/remotes/origin/main
bash scripts/release-guard.sh --tag "$tag" --commit "$commit"

# The full gate must be green on this exact commit.
test "$(gh api \
  "repos/${GITHUB_REPOSITORY}/commits/${commit}/check-runs?check_name=Gate%20success" \
  --jq '[.check_runs[] | select(.name == "Gate success" and .conclusion == "success")] | length > 0')" = "true"

# Reject an unpinned image and an empty cargo-deb version before any build.
printf '%s' "$BUILD_IMAGE_UBUNTU" | grep -Eqx 'ubuntu:22\.04@sha256:[0-9a-f]{64}'
printf '%s' "$CARGO_DEB_VERSION" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?'
```

The `prepare` job declares `permissions: { contents: read, checks: read }`, checks out with
`fetch-depth: 0` (a shallow clone cannot prove ancestry), and runs with
`GH_TOKEN: ${{ github.token }}` in the environment so `gh` can read the check runs.
`scripts/release-guard.sh` checks that the tag is semver, that it equals the root
`[workspace.package] version`, that no member crate declares a literal `version`, and that the commit
is an ancestor of `origin/main`. The check-run lookup fails if the merge commit never ran the gate.
A dispatch run is a rehearsal: it takes the version from the input, publishes nothing, and leaves no
version record.

Never rewrite `Cargo.toml`/`Cargo.lock` at tag time. A release must be reproducible from the committed
source; rewriting the manifest makes the tag and the source disagree.

`prepare` exports the derived values once, so no later job parses the tag:

```sh
base="${tag%%-*}"
pkg_version="$base"
# The artifact store rewrites `~` to `.` in file names; use the dot form everywhere.
deb_version="${tag//-/.}"
prerelease=false
if [ "$tag" != "$base" ]; then
  prerelease=true
fi

{
  printf 'version=%s\n' "$tag"
  printf 'pkg_version=%s\n' "$pkg_version"
  printf 'deb_version=%s\n' "$deb_version"
  printf 'prerelease=%s\n' "$prerelease"
} >> "$GITHUB_OUTPUT"
```

The same step rejects an unpinned image tag (`ubuntu:22.04`) or an empty `cargo-deb` version before
any build, not in the build.

### 6.3 Build — macOS (`macos-15`)

Artifacts: `sagemcom-<version>.pkg` (both binaries, the signed `sagemcom-daemon.app` bundle, the
service templates and the docs) and `sagemcom-<version>.dmg`.

1. `test "$(uname -m)" = arm64`.
2. `cargo build --release --locked -p sagemcom-cli -p sagemcom-daemon`.
3. `codesign --force --options runtime --timestamp --sign "$DEVELOPER_ID_APPLICATION_IDENTITY"` on
   **each binary before packaging**.
4. Stage `dist/pkgroot`:
   - `usr/local/bin/{sagemcom,sagemcom-daemon}` (0755)
   - `usr/local/libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon` (0755) and
     its `Info.plist` (0644, rendered from `packaging/sagemcom-daemon.app.Info.plist`)
   - `usr/local/share/sagemcom/packaging/{ca.buckaway.sagemcom-daemon.plist.in,sagemcom-daemon.service.in}` (0644)
   - `usr/local/share/doc/sagemcom/{LICENSE,README.txt,config.toml.example}` (0644)
5. Sign the daemon app bundle, so its sealed `Info.plist` and nested executable share one identity:
   `plutil -lint dist/pkgroot/usr/local/libexec/sagemcom/sagemcom-daemon.app/Contents/Info.plist`,
   then `codesign --force --options runtime --timestamp --sign
   "$DEVELOPER_ID_APPLICATION_IDENTITY" dist/pkgroot/usr/local/libexec/sagemcom/sagemcom-daemon.app`,
   then `codesign --verify --strict` on the same bundle. Use no `--deep`: the bundle signs its own
   main executable, and `--deep` would re-sign it.
6. `pkgbuild --root dist/pkgroot --identifier com.mbuckaway.sagemcom --version "$PKG_VERSION"
   --install-location / dist/sagemcom-component.pkg`, then `productsign --sign
   "$DEVELOPER_ID_INSTALLER_IDENTITY" dist/sagemcom-component.pkg "dist/sagemcom-${VERSION}.pkg"`.
   Ship the flat component pkg: a `productbuild` product archive that wraps it makes the notary
   service unable to extract the payload (verified 2026-12-11 — the component pkg notarizes, the
   wrapped product is rejected with "contents could not be extracted"). The receipt version is
   `PKG_VERSION`, not the SemVer string (Installer does not order a hyphenated version; `rules` §4).
7. Notarize and staple the pkg: `xcrun notarytool submit "dist/sagemcom-${VERSION}.pkg"
   --key "$RUNNER_TEMP/AuthKey.p8" --key-id "$APPSTORE_API_KEY_ID" [--issuer
   "$APPSTORE_API_ISSUER_ID"] --wait`, then `xcrun stapler staple
   "dist/sagemcom-${VERSION}.pkg"`. Pass `--issuer` for a Team API key and omit it for an
   Individual key; the workflow adds it only when `APPSTORE_API_ISSUER_ID` is set.
8. Build the dmg with `hdiutil create -volname "sagemcom ${VERSION}" -srcfolder dist/dmg -ov
   -format UDZO "dist/sagemcom-${VERSION}.dmg"`. Sign it with
   `codesign --force --timestamp --sign "$DEVELOPER_ID_APPLICATION_IDENTITY"`, then notarize and
   staple it the same way.
9. Verify before upload: `pkgutil --check-signature "dist/sagemcom-${VERSION}.pkg"` and
   `spctl --assess --type install "dist/sagemcom-${VERSION}.pkg"`.

The binary **and the app bundle** are signed **before** `pkgbuild`; a package around an unsigned
binary is rejected by Gatekeeper even when the package itself is signed.

### 6.4 Build — Linux `.deb` (`ubuntu-24.04`, `ubuntu-24.04-arm`; matrix)

Artifacts: `sagemcom_<deb-version>_amd64.deb`, `sagemcom_<deb-version>_arm64.deb` and
`sagemcom_<deb-version>_armhf.deb` (one package per architecture, containing both binaries and the
service templates).

1. Assert `dpkg --print-architecture` equals the matrix value (`amd64`/`arm64`). Skip the assert for
   `armhf`: it has no native runner, so its matrix row is `ubuntu-24.04` with
   `bin_dir: target/armv7-unknown-linux-gnueabihf/release`.
2. Run the build **inside** the digest-pinned image, natively for the runner's architecture:

```sh
docker run --rm -v "$PWD:/w" -w /w -e CARGO_DEB_VERSION \
  "$BUILD_IMAGE_UBUNTU" \
  bash -euc '
    apt-get update
    apt-get install -y --no-install-recommends \
      build-essential curl ca-certificates pkg-config
    curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    . "$HOME/.cargo/env"
    cargo install --locked --version "$CARGO_DEB_VERSION" cargo-deb
    cargo build --release --locked
    cargo deb --no-build -p sagemcom-cli --deb-version "$DEB_VERSION"
  '
```

`ubuntu:22.04` is the glibc 2.35 floor from `rules/releasing-rust-applications.md` §10. Do not
cross-build with zigbuild; do not build on the host's glibc and hope.

The `armhf` leg cross-compiles ARMv7 on the x86_64 `ubuntu-24.04` runner, still inside the pinned
image so the glibc floor holds:

```sh
docker run --rm -v "$PWD:/w" -w /w -e CARGO_DEB_VERSION \
  "$BUILD_IMAGE_UBUNTU" \
  bash -euc '
    apt-get update
    apt-get install -y --no-install-recommends \
      build-essential curl ca-certificates pkg-config gcc-arm-linux-gnueabihf
    curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    . "$HOME/.cargo/env"
    rustup target add armv7-unknown-linux-gnueabihf
    cargo install --locked --version "$CARGO_DEB_VERSION" cargo-deb
    export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER=arm-linux-gnueabihf-gcc
    cargo build --release --locked \
      --target armv7-unknown-linux-gnueabihf -p sagemcom-cli -p sagemcom-daemon
    cargo deb --no-build --target armv7-unknown-linux-gnueabihf \
      -p sagemcom-cli --deb-version "$DEB_VERSION"
  '
```

3. Name the package. cargo-deb writes a Debian revision suffix, so the job finds
   `target/**/sagemcom_*_${ARCH}.deb` (the cross build writes under the target triple) and copies it
   to `sagemcom_${DEB_VERSION}_${ARCH}.deb`.
4. glibc assert over both built binaries (for `armhf`, under
   `target/armv7-unknown-linux-gnueabihf/release/`):

```sh
for binary in target/release/sagemcom target/release/sagemcom-daemon; do
  max="$(readelf --version-info "$binary" \
    | grep -o 'GLIBC_[0-9.]*' | sed 's/^GLIBC_//' | sort -Vu | tail -1)"
  test "$(printf '%s\n2.35\n' "$max" | sort -V | tail -1)" = "2.35"
done
```

A symbol above the floor means the image drifted; fix the image or bump the declared
`Depends: libc6 (>= X)` deliberately — never ship a binary that needs a newer glibc than the package
declares.

5. Install the policy tools with `sudo apt-get install -y lintian minisign`.
6. `lintian --fail-on warning` on the `.deb`; a policy tag is fixed or given a `lintian-overrides`
   entry **with a reason**, never a blanket silence.
7. Assert the package contents: `dpkg-deb -c` shows `/usr/bin/sagemcom`,
   `/usr/bin/sagemcom-daemon`, `/usr/share/sagemcom/packaging/ca.buckaway.sagemcom-daemon.plist.in`
   and `/usr/share/sagemcom/packaging/sagemcom-daemon.service.in`.

`[package.metadata.deb]` lives in `crates/sagemcom-cli/Cargo.toml` (the package that produces the
payload). A binary asset uses the magic `target/release/<bin>` prefix, which cargo-deb resolves
against the workspace target directory: `target/release/sagemcom` → `usr/bin/` (755) and
`target/release/sagemcom-daemon` → `usr/bin/` (755). The two templates use `../../packaging/...`
and resolve from the package root to `usr/share/sagemcom/packaging/` (644). `license-file` uses
`../../LICENSE`, and `depends = "$auto"` lets cargo-deb fill the library dependencies. The job
asserts that the built `.deb` contains the two binaries and the two templates at those paths. No
`/etc` conffile: a conffile turns every upgrade into a dpkg prompt for a file the caller owns.

### 6.5 Integrity (`ubuntu-24.04`)

```sh
cd dist
sha256sum "sagemcom-${VERSION}.pkg" "sagemcom-${VERSION}.dmg" \
  "sagemcom_${DEB_VERSION}_arm64.deb" "sagemcom_${DEB_VERSION}_amd64.deb" \
  "sagemcom_${DEB_VERSION}_armhf.deb" > SHA256SUMS
cd ..
umask 077
key="$RUNNER_TEMP/minisign.key"
printf '%s' "$MINISIGN_SECRET_KEY" > "$key"
chmod 600 "$key"
minisign -Sm dist/SHA256SUMS -s "$key"
minisign -Vm dist/SHA256SUMS -P "$(tail -n1 packaging/minisign.pub)"
rm -f "$key"
```

The secret key is materialized from `MINISIGN_SECRET_KEY` into a `0600` file, used, and deleted in
the same step. `packaging/minisign.pub` is generated by the operator and committed; the secret never
is. `SHA256SUMS` covers the pkg, the dmg, and all three debs. An artifact that is not listed is not
verifiable.

### 6.6 Publish (`ubuntu-24.04`, `permissions: contents: write`)

1. Create the release as a **draft** if absent; never overwrite a published release.
2. Upload every asset. Idempotency rule: if an asset of the same name exists, compare its SHA-256
   with the new file — identical means skip, different means **fail**. A published version is
   immutable; the fix is a new version, not `--clobber`.
3. Attach the pkg, the dmg, all three debs (including `armhf`), `SHA256SUMS`, and
   `SHA256SUMS.minisig`.
4. Update the Homebrew cask in the same job, tag runs only. Read the pkg digest out of
   `SHA256SUMS`, rewrite `version` and `sha256` in `Casks/sagemcom.rb`, then push
   `chore/cask-<version>` and open a PR. An unchanged cask is a no-op; a pkg with no rewritable cask
   fails the job. The cask PR still passes the `cask` gate (§4.10) before it merges.
5. Write release notes from `gh release create --generate-notes`.

### 6.7 Round-trip proof

A built artifact is not a verified one. Two independent jobs download from the **published release
object** (draft, authenticated) and prove installation and operation. A draft release is visible to
`GITHUB_TOKEN` only with `contents: write`; both round-trip jobs request it, or `gh release download`
reports `release not found`.

`roundtrip-macos` (`macos-15`):

```sh
gh release download "$TAG" --dir dist --clobber
minisign -Vm dist/SHA256SUMS -P "$(tail -n1 packaging/minisign.pub)"
grep -F " sagemcom-${VERSION}.dmg" dist/SHA256SUMS > "$RUNNER_TEMP/dmg.sha256"
(cd dist && shasum -a 256 -c "$RUNNER_TEMP/dmg.sha256")
spctl --assess --type open --context context:primary-signature \
  "dist/sagemcom-${VERSION}.dmg"

mount="$RUNNER_TEMP/sagemcom-dmg"
mkdir -p "$mount"
hdiutil attach -nobrowse -readonly -mountpoint "$mount" \
  "dist/sagemcom-${VERSION}.dmg"
pkgutil --check-signature "$mount/sagemcom-${VERSION}.pkg"
spctl --assess --type install "$mount/sagemcom-${VERSION}.pkg"
sudo installer -pkg "$mount/sagemcom-${VERSION}.pkg" -target /
/usr/local/bin/sagemcom --version | grep -Fx "sagemcom ${VERSION}"
/usr/local/bin/sagemcom-daemon --version | grep -Fx "sagemcom-daemon ${VERSION}"
```

Then, in a temporary `HOME`:

- `sagemcom config init` writes `~/.config/sagemcom/config.toml`, mode 0600, with the three required
  keys empty and the `[output]` defaults (`format = "human"`, `color = "auto"`, the twelve
  `[output.colors]` roles from §7.1).
- `sagemcom config init` again **without** `--force` exits non-zero (the negative case: the tool
  refuses to overwrite operator state).
- `sagemcom config doctor` on the fresh file exits 8 and names `modem.host`; after
  `sagemcom config set modem.host <host>`, `modem.user <user>` and `modem.password --stdin`, the
  file still has mode 0600 and the password is redacted by `config get modem.password` and
  `daemon config show`.
- `sagemcom-daemon install` renders `~/Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist`
  with the resolved binary and `--config` paths; assert the full §7.2 key set — `Label`,
  `ProgramArguments`, `RunAtLoad`, `KeepAlive`, `Umask` decimal `63` (= `077`),
  `StandardErrorPath` — and that the plist contains no `StandardOutPath` and no secret.
- `sagemcom-daemon uninstall` removes the plist and leaves `config.toml` in place. `uninstall` is
  idempotent: with no service loaded it still removes the file and exits 0, which is what the
  round-trip asserts (the job never bootstraps the service — starting it would make it probe and
  eventually reboot a nonexistent modem).
- The installed daemon bundle exists at
  `/usr/local/libexec/sagemcom/sagemcom-daemon.app`; `plutil -lint` and `codesign --verify --strict`
  pass on it, `CFBundleIdentifier` is `ca.buckaway.sagemcom-daemon`, and the rendered LaunchAgent's
  `ProgramArguments` names `Contents/MacOS/sagemcom-daemon`.
- Remove the installed package: `sudo pkgutil --forget com.mbuckaway.sagemcom`, remove
  `/usr/local/bin/sagemcom`, `/usr/local/bin/sagemcom-daemon`, `/usr/local/libexec/sagemcom`,
  `/usr/local/share/sagemcom` and `/usr/local/share/doc/sagemcom`, then detach the dmg.

Data-dir override: the release ships no runtime data payload, so the `SAGEMCOM_DATA_DIR` relocation
and "fails without data" legs are **not applicable**. This is a named exclusion — `gui_xpaths.json`
is not bundled while its provenance is `BLOCKING` (`PARITY.md` §7.3). Do not invent a data directory
to make a checklist row pass.

`roundtrip-deb` (matrix `ubuntu-24.04`/`ubuntu-24.04-arm`; no `armhf` leg, because no hosted runner
can execute an ARMv7 package):

```sh
gh release download "$TAG" --dir dist --clobber \
  --pattern SHA256SUMS --pattern SHA256SUMS.minisig \
  --pattern "sagemcom_${DEB_VERSION}_${ARCH}.deb"
minisign -Vm dist/SHA256SUMS -P "$(tail -n1 packaging/minisign.pub)"
grep -F " sagemcom_${DEB_VERSION}_${ARCH}.deb" dist/SHA256SUMS \
  > "$RUNNER_TEMP/deb.sha256"
(cd dist && sha256sum -c "$RUNNER_TEMP/deb.sha256")
sudo apt-get install -y "./dist/sagemcom_${DEB_VERSION}_${ARCH}.deb"
/usr/bin/sagemcom --version | grep -Fx "sagemcom ${VERSION}"
/usr/bin/sagemcom-daemon --version | grep -Fx "sagemcom-daemon ${VERSION}"
dpkg -L sagemcom | grep -Fx /usr/bin/sagemcom
dpkg -L sagemcom | grep -Fx /usr/bin/sagemcom-daemon
dpkg -L sagemcom | grep -Fx /usr/share/sagemcom/packaging/ca.buckaway.sagemcom-daemon.plist.in
dpkg -L sagemcom | grep -Fx /usr/share/sagemcom/packaging/sagemcom-daemon.service.in
```

Then the same temp-`HOME` config/install/uninstall checks with the systemd unit instead of
the plist, then `sudo apt-get purge -y sagemcom`. The unit assertions: `ExecStart` names the installed
binary and `%h/.config/sagemcom/config.toml`; `Restart=on-failure`; `TimeoutStopSec=10`;
`Type=simple`; `WantedBy=default.target`; `UMask=0077`; no secret in the unit.

The `armhf` package is verified by `lintian`, the glibc assert and its `SHA256SUMS` digest, but it is
not installed by CI; the apt repository still publishes it for ARMv7 hosts. No test in either
round-trip job connects to a modem. The daemon is never started against hardware; `install` only
renders the service file.

### 6.8 Promote (`ubuntu-24.04`)

Only `promote` makes the release installable:

1. Assert both round-trip jobs succeeded (`needs: [prepare, roundtrip-macos, roundtrip-deb]`).
2. Flip the draft to published (`gh release edit "$TAG" --draft=false --prerelease=<bool>`).
3. Re-fetch the **public** asset URLs (`curl -fsSL`) for `SHA256SUMS`, `SHA256SUMS.minisig`, and the
   three debs; verify the signature and every digest again. This proves the consumer path, not just
   the API path. A private repo uses `Authorization: token $GITHUB_TOKEN` on the asset API.
4. Flipping the draft to published fires `apt-repo.yml` (§6.10), which rebuilds the Pages archive for
   `stable` from the published debs.

A green `publish` is not a release. A release is green only when `promote` is green.

### 6.9 Release artifact names

| Artifact | Name |
|---|---|
| macOS package | `sagemcom-<version>.pkg` |
| macOS disk image | `sagemcom-<version>.dmg` |
| Debian arm64 | `sagemcom_<deb-version>_arm64.deb` |
| Debian amd64 | `sagemcom_<deb-version>_amd64.deb` |
| Debian armhf | `sagemcom_<deb-version>_armhf.deb` |
| Checksums | `SHA256SUMS` |
| Checksum signature | `SHA256SUMS.minisig` |

### 6.10 Apt repository (`apt-repo.yml`, `ubuntu-24.04`)

A published, non-prerelease `v*` release triggers `.github/workflows/apt-repo.yml`. It does not run
for a prerelease tag (a `-` in the version) or for a dispatch rehearsal, so a distribution test never
moves `stable`.

1. Resolve `DEB_VERSION` from the tag and download the three debs from the release with `gh release
   download`.
2. Build a flat archive under the Pages root: `pool/main/` holds the three `.deb` files;
   `apt-ftparchive packages` writes `dists/stable/main/binary-{amd64,arm64,armhf}/Packages` (plus
   `.gz`); `apt-ftparchive release` writes `dists/stable/Release` with `Suite: stable`,
   `Components: main` and `Architectures: amd64 arm64 armhf`.
3. Sign `Release` into `InRelease` with the repository's GPG key. The private key is the Actions
   secret `APT_SIGNING_KEY`; it is imported into a temporary `GNUPGHOME`, used for
   `gpg --clearsign`, and the home is removed in an `if: always()` step. The public half is exported
   from the same imported key as `sagemcom-archive-keyring.gpg` at the Pages root, so the archive is
   self-contained and no key material is committed.
4. Assert every index lists exactly its own package and the `Architectures` line matches, then deploy
   the Pages artifact. The base URL is `https://mbuckaway.github.io/sagemcom-cli-rs/`.

The consumer side is `scripts/install.sh`: it downloads the keyring to
`/usr/share/keyrings/sagemcom-archive-keyring.gpg`, writes the deb822 file
`/etc/apt/sources.list.d/sagemcom.sources` with `Signed-By:` pinned to that keyring, runs
`apt-get update` and `apt-get install -y sagemcom` (see `docs/runbooks/apt-repo.md`). Key rotation
means replacing `APT_SIGNING_KEY` and asking every client to re-fetch the keyring, because each
client's `Signed-By` pins the installed file.

---

## 7. Daemon packaging

The daemon is a user-level service. The package installs binaries and templates; it never writes
into a user's home as root, and it never starts the service. `sagemcom-daemon install` renders the
template, writes it into the invoking user's home, and prints the enable command (`DESIGN.md` §10.8).

### 7.1 Payload layout

| Path | Mode | Owner | In `.pkg` | In `.deb` |
|---|---|---|---|---|
| `sagemcom` (CLI) | 0755 | root | `/usr/local/bin/` | `/usr/bin/` |
| `sagemcom-daemon` | 0755 | root | `/usr/local/bin/` | `/usr/bin/` |
| Daemon app bundle `sagemcom-daemon.app` (`Contents/Info.plist` 0644, `Contents/MacOS/sagemcom-daemon` 0755) | 0755 dir | root | `/usr/local/libexec/sagemcom/` | — |
| LaunchAgent template `ca.buckaway.sagemcom-daemon.plist.in` | 0644 | root | `/usr/local/share/sagemcom/packaging/` | `/usr/share/sagemcom/packaging/` |
| systemd template `sagemcom-daemon.service.in` | 0644 | root | `/usr/local/share/sagemcom/packaging/` | `/usr/share/sagemcom/packaging/` |
| `LICENSE`, `README.txt`, `config.toml.example` | 0644 | root | `/usr/local/share/doc/sagemcom/` | — |

The templates are resolved at runtime from `std::env::current_exe()` (canonicalized) →
`<dir(exe)>/../share/sagemcom/packaging/`, then `$XDG_DATA_DIRS`, with `$SAGEMCOM_DATA_DIR` as the
explicit override — the data-resolution rule in `rules/porting-python-to-rust.md` §9. Nothing is
`include_str!`-ed into the binary except the version.

No package ships a conffile in `/etc`; no package installs a system-wide launchd job or system unit.
The 24/7 root service is a documented opt-in (`ARCHITECTURE.md` §8.4), not the default.

The packaged `config.toml.example` and the `sagemcom config init` template carry the `[output]`
defaults: `format = "human"` (`human`, `json`, `pretty`, `jsonl`, `tsv` or `raw`), `color = "auto"`
(`auto`, `always` or `never`), and the twelve `[output.colors]` roles (`heading = "brightcyan"`,
`key = "brightblue"`, `string = "default"`, `number = "brightyellow"`,
`boolean_true = "brightgreen"`, `boolean_false = "brightred"`, `null = "grey"`,
`info = "brightcyan"`, `ok = "brightgreen"`, `warn = "brightyellow"`, `error = "brightred"`,
`muted = "grey"`). `--output` and `--color` override them for one run; no environment variable sets
them.

### 7.2 LaunchAgent (macOS)

Installed by `sagemcom-daemon install` to
`~/Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist`, mode 0644, with these keys:

| Key | Value |
|---|---|
| `Label` | `ca.buckaway.sagemcom-daemon` |
| `ProgramArguments` | `<abs path to the resolved daemon binary>`, `--config`, `<abs path to ~/.config/sagemcom/config.toml>` |
| `RunAtLoad` | `true` |
| `KeepAlive` | `true` |
| `Umask` | `63` (decimal; umask `077`) |
| `StandardErrorPath` | `~/Library/Logs/sagemcom-daemon.err.log` |

`Umask` is the decimal integer `63`, not `077`: `launchd.plist` reads an integer as
decimal, so the octal-looking `077` would mean umask 115. The template carries
`<!-- 0o077 -->` beside `<integer>63</integer>`.

The plist carries **no** `StandardOutPath`: the daemon tees its `tracing` events to stdout and
to its own rotating `~/Library/Logs/sagemcom-daemon.log` (0600, five files of 10 MiB,
`DESIGN.md` §10.9). `StandardErrorPath` stays for stderr and launchd failures.

The plist carries **no** `EnvironmentVariables` block and no secret: the daemon reads the password
from `modem.password` in the 0600 `~/.config/sagemcom/config.toml` (`DESIGN.md` §10.1). A password
in a plist would be a secret on disk in a world-readable location, and no environment variable sets
a setting.

Commands:

```sh
launchctl bootstrap "gui/$(id -u)" "$HOME/Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist"
launchctl print "gui/$(id -u)/ca.buckaway.sagemcom-daemon"
launchctl bootout "gui/$(id -u)/ca.buckaway.sagemcom-daemon"
```

`sagemcom-daemon install` prints the `bootstrap` line and the `sagemcom-daemon authorize` step; it
never runs either. It resolves the program argument as `$SAGEMCOM_DAEMON_BINARY`, then the app
bundle's executable when the bundle is installed, then the running binary (`DESIGN.md` §10.8).
`sagemcom-daemon start` runs `launchctl print` to decide between `bootstrap` (stopped label) and
`kickstart -k` (loaded label). `uninstall` runs `bootout` and removes the plist, leaving the config
and logs.

### 7.3 systemd user unit (Linux)

Installed by `sagemcom-daemon install` to
`~/.config/systemd/user/sagemcom-daemon.service`, mode 0644:

```ini
[Unit]
Description=sagemcom modem connectivity monitor
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart="<abs path to sagemcom-daemon>" --config "%h/.config/sagemcom/config.toml"
Restart=on-failure
RestartSec=10
TimeoutStopSec=10
UMask=0077

[Install]
WantedBy=default.target
```

`install` renders the binary as an absolute path (for a `.deb` install it is
`/usr/bin/sagemcom-daemon`). It does not start from `%h/.local/bin`; the running executable is
canonicalized and substituted whole. The config stays `%h/.config/sagemcom/config.toml` for the home
default, and a custom `--config` is rendered as an absolute path. `%h` is the systemd user-home
expansion; it is not shell-expanded by the renderer. Both substituted paths are quoted, so a path
with spaces stays one argument, and a literal `%` in a custom path is doubled to `%%` so systemd
does not expand it. `WantedBy=default.target` is required for `systemctl --user enable` to create
the symlink. `UMask=0077` guarantees the 0600 socket and log modes in `ARCHITECTURE.md` §8.3 even if
the daemon forgets a `chmod`. `Type=simple` and no `sd-notify` are deliberate (`DESIGN.md` §10.7).

Commands:

```sh
systemctl --user daemon-reload
systemctl --user enable --now sagemcom-daemon
systemctl --user status sagemcom-daemon
journalctl --user -u sagemcom-daemon -f
systemctl --user disable --now sagemcom-daemon
loginctl enable-linger "$USER"     # optional: survive logout (24/7 opt-in)
```

`sagemcom-daemon install` prints the `daemon-reload` + `enable --now` lines. It never enables
silently. `sagemcom-daemon start` runs `systemctl --user daemon-reload` then `systemctl --user start
sagemcom-daemon`; a failure names the `loginctl enable-linger <user>` hint.

### 7.4 Install and uninstall order

macOS:

1. `sagemcom config init` → `~/.config/sagemcom/config.toml`; then `sagemcom config set modem.host
   <host>`, `sagemcom config set modem.user <user>` and `sagemcom config set modem.password --stdin`.
2. The file is mode 0600 and the password is redacted on read.
3. `sagemcom-daemon install`; then `sagemcom-daemon authorize` and answer the Local Network prompt;
   then `sagemcom-daemon start` (or run the printed `launchctl bootstrap` line by hand).
4. `sagemcom config doctor` exits 0; `sagemcom daemon status` (0600 socket),
   `tail -n 50 ~/Library/Logs/sagemcom-daemon.log`, and
   `tail -n 50 ~/Library/Logs/sagemcom-daemon.err.log` for launchd stderr.
5. Uninstall: `sagemcom-daemon uninstall`; then remove the package and, if desired, the config/logs.

Linux:

1. `sagemcom config init`; `config set modem.host <host>`, `config set modem.user <user>` and
   `config set modem.password --stdin`.
2. `sagemcom-daemon install`; then `sagemcom-daemon start` (or run `systemctl --user daemon-reload
   && systemctl --user enable --now sagemcom-daemon` by hand).
3. `sagemcom config doctor` exits 0; `sagemcom daemon status`; `journalctl --user -u sagemcom-daemon
   -n 50` (or the path set in `logging.file`).
4. Uninstall: `sagemcom-daemon uninstall` **before** `apt-get remove`/`apt-get purge` — the user unit
   lives in the user's home and a root package script must not touch it.

Detailed operator instructions, including verification and troubleshooting, are in
`docs/runbooks/daemon-install.md`.

---

## 8. The live reboot acceptance test — an optional operator drill

This is the only test that proves the must-have "reboot the modem" path against real hardware. It is
disruptive (the modem drops the link), it is **never** a CI job, and **no agent may execute it** —
not the main session, not a subagent, not through `client.reboot()`, `sagemcom system reboot`, or the
daemon's `POST /v1/reboot` (`AGENTS.md`, plan Decision 8, `ARCHITECTURE.md` C1/ADR-009,
`DESIGN.md` §15.4, `PINS.md:42-47`).

Agent-run tests prove the request shape and the response parsing: `-P unit: api_reboot_action`,
`-P unit: api_reboot_connector_only`, `-P unit: api_reboot_post_send_io_not_resent`, with a mock
client that records the call. The CLI tests
`test_cli_system_reboot_with_yes_sends_one_reboot_action`,
`test_cli_system_reboot_without_yes_exits_six_and_sends_nothing` and
`test_cli_system_reboot_dry_run_matches_rt06_bytes_and_sends_nothing` run against the loopback fake
modem in the functional gate; the daemon's `control_reboot_requires_confirm` exists from RE12 (a
mock client, never a live modem). None of these proves the modem accepts a reboot and recovers.

### 8.1 Running it

The drill is optional. The operator runs `docs/runbooks/live-acceptance.md` against the exact commit
that will be tagged — `origin/main` HEAD — when they want a live proof on that hardware. It records
no release state: no repository variable, no workflow check, no condition on the tag. The redacted
transcript is kept with the release record; it is never committed with live credential material, and
secret hygiene is `PARITY.md` §5.7. A tag does not wait for it.

### 8.2 The agent's obligation

An agent may write the procedure, prepare commands, and read a transcript. An agent may not run the
test, may not start the daemon in a mode where it could reboot, and may not "helpfully" issue one
reboot to check the path. A change that adds a live reboot to a test, a script, a workflow, or a
Makefile is rejected: the only permitted reboot paths in the repository are the product code, the
mock in tests, and the `--dry-run` shape capture.

---

## 9. Fail-loud table

| Symptom | Cause | Action |
|---|---|---|
| PR waits forever on `Gate success`; no check ever appears | job or workflow renamed, or the protection rule references a stale string | Inspect `gh api repos/<o>/<r>/commits/<sha>/check-runs`; restore the exact job `name: Gate success` and the job id `gate-success`; never rename without updating protection in the same PR |
| Job stays queued, then never starts | runner label mismatch (bare `self-hosted`, `-latest`, or an arm label not enabled) | Fix the label to a set the account actually declares; a queued-forever job is a label bug, not a slow runner. Check `OPEN:` in §2.2 for `ubuntu-24.04-arm` |
| `Gate success` is green while a job shows `skipped` | aggregator not `if: always()`, or the whitelist missing a job | Fix the aggregator; a skipped gate job must fail the context |
| `unit` red with `count=0` | nextest profile filter typo, or the default `none()` profile selected | Fix `.config/nextest.toml`; never delete the count assert |
| Coverage 89.x % | new untested branch | Add tests. Never lower the floor, never add an exclusion, never edit the floor in a release PR |
| `tag vX does not match root version Y` | version bump not merged, or the tag was cut from the wrong commit | Bump the root `[workspace.package] version` in a PR, merge, re-tag with a **new** tag; never force-move the old one |
| tag is not an ancestor of `origin/main` | tag cut on a topic branch | Delete the unmerged tag locally, merge the PR, tag `origin/main` |
| `GLIBC_2.3x` assert fails | build image drifted, or a dependency needs newer glibc | Rebuild in the pinned digest; if the floor must move, change `Depends:` and this doc in the same PR |
| `minisign -V` fails in round-trip | wrong public key, or `SHA256SUMS` rebuilt after signing | Rebuild the checksums, re-sign, re-upload as a new version; never publish an unverified artifact |
| `.pkg` installs but `spctl` rejects | binary not signed before packaging, or notarization ticket not stapled | Re-run `codesign` on the binaries, `productsign`, notarize, staple; a signed-only package is never published |
| `publish` 422 on an asset name | asset already attached with different bytes | A published version is immutable; bump the version. Identical bytes may skip |
| `roundtrip` red after `publish` | artifact, signature, or install is broken | Do not `promote`; delete the draft release, fix, new tag |
| `promote` public fetch 404 (private repo) | the asset API needs an authenticated request | Use the token on the asset API; the web download endpoint rejects some tokens (`rules/releasing-rust-applications.md` §8) |
| `sagemcom --version` does not contain the tag | `CARGO_PKG_VERSION` not inherited from the root, or a stale binary | Fix the manifest; rebuild. Do not weaken the guard |
| daemon `install` renders the wrong binary path | `current_exe` not canonicalized, or data-dir resolution broke | Fix resolution; the round-trip job's assertions are the regression test |
| `apt-get install ./x.deb` fails on a missing lib | `Depends:` under-declared | Add the dependency and the matching glibc assert; never ship with `--force-depends` |

---

## 10. Release checklist

Do not tag until every box is true.

- [ ] `main` is PR-only and the merge commit's `Gate success` context is green on the exact SHA to
      be tagged.
- [ ] Root `[workspace.package] version` bumped by a merged PR; every member inherits; the tag
      `v<version>` matches it.
- [ ] The commit is an ancestor of `origin/main`; `git log <previous-tag>..origin/main` shows only
      the intended change.
- [ ] `-P functional` and `-P integration` suites green locally on that SHA (release gate, §4.9).
- [ ] Signing material present: **one** Developer ID `.p12` holding both the Application and
      Installer identities, its password, the App Store Connect key, `MINISIGN_SECRET_KEY` and the
      apt-repo `APT_SIGNING_KEY`; `security find-identity -v -p codesigning` lists both identities
      (the workflow greps them).
- [ ] The `cask` gate is green when `Casks/sagemcom.rb` changed (`brew style` and `brew audit`).
- [ ] `BUILD_IMAGE_UBUNTU` contains a `@sha256:` digest; `CARGO_DEB_VERSION` is a semver.
- [ ] The Kani scheduled lane is green (or its red is understood and recorded; it does not block the
      merge, but a red proof is not ignored).
- [ ] `release.yml` `prepare` → `build-*` → `integrity` → `publish` → `roundtrip-*` → `promote` are
      all green; `promote` attached and verified the public assets.
- [ ] `SHA256SUMS` and `SHA256SUMS.minisig` are attached; the signature verifies with the committed
      public key.
- [ ] Operator installed the published `.pkg` on macOS ARM and the `.deb` on Linux arm64 and amd64;
      `sagemcom --version` matches; `sagemcom-daemon install` rendered the service;
      `sagemcom-daemon authorize` granted Local Network access (a fresh
      `local-network-grant` marker on macOS, or the Linux no-op); `sagemcom-daemon start` started it;
      `sagemcom daemon status` answered and the macOS log shows an `ok=true` cycle. The armhf `.deb`
      is cross-built and digest-verified, not CI-installed.
- [ ] The cask PR (`chore/cask-<version>`) is open or merged, and the cask's `version`/`sha256`
      match the published pkg.
- [ ] `apt-repo.yml` is green for the published release; `dists/stable/InRelease` verifies with the
      published `sagemcom-archive-keyring.gpg` and lists `amd64 arm64 armhf`.
- [ ] The release notes state the tag, the commit, and any named omission.

---

## 11. Local gate

The local gate is one command:

```sh
bash scripts/validate-rust.sh
```

Run it before opening a PR. A local pass is not a substitute for the required context. The script
runs these steps, in order, and reports `ok:` or `FAIL:` for each:

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"

cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --doc --workspace --locked

cargo nextest list -P unit --locked --message-format json > "${TMPDIR:-/tmp}/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/unit-list.json"
cargo nextest list -P functional --locked --message-format json > "${TMPDIR:-/tmp}/functional-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/functional-list.json"
cargo nextest run -P unit --locked --no-fail-fast
cargo nextest run -P functional --locked --no-fail-fast

cargo +nightly-2026-11-05 llvm-cov clean --workspace
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P unit --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov nextest --no-report -P functional --locked --branch \
  --ignore-filename-regex 'src/main\.rs$'
cargo +nightly-2026-11-05 llvm-cov report --branch --json \
  --ignore-filename-regex 'src/main\.rs$' \
  --output-path target/llvm-cov.json
jq -e '.data[0].totals.lines.percent >= 90 and .data[0].totals.branches.percent >= 90
  and .data[0].totals.branches.count > 0' target/llvm-cov.json

cargo deny --locked --config deny.toml check
cargo audit
cargo machete
cargo hack check --rust-version --workspace --all-targets --locked

bash scripts/fixtures-verify.sh
bash scripts/parity-tests-verify.sh --check
grep -RIn --exclude-dir=target -E '#\[[[:space:]]*ignore\b|autotests *= *false|required-features *=' crates/
grep -RIn --exclude-dir=target -E 'operator_live_reboot|live_reboot' crates/
```

The no-skip and live-reboot steps are fail-closed: grep status 1 (no match) passes, status 0 (a
match) fails, and any other status also fails. The release gate additionally runs the integration
profile:

```sh
cargo nextest run -P integration --locked --no-fail-fast
```

`scripts/validate-rust.sh` exists and runs exactly this list. It must not add or omit a step relative
to §4. When the two disagree, the workflow step list is authoritative and the script is fixed in the
same PR.

---

## 12. Rollback

- **Never move, delete, or re-push a tag.** A bad release is fixed by a new version.
- **Unpublish** the bad release so nobody installs it: delete the release object (assets disappear;
  the tag remains as history) or mark it a pre-release with a warning. Then revert the change on
  `main` through a PR, bump the patch version, and cut a new tag.
- **macOS:** the `.pkg` receipt is per-version; `sudo pkgutil --forget com.mbuckaway.sagemcom` plus
  removing `/usr/local/bin/sagemcom*`, `/usr/local/libexec/sagemcom` and `/usr/local/share/sagemcom`
  returns the host to the previous state. Installing the previous `.pkg` is the downgrade.
- **Linux:** `sudo apt-mark hold sagemcom`, `sudo apt-get install --allow-downgrades
  sagemcom=<previous-deb-version>`, `sudo apt-mark unhold sagemcom`. The previous `.deb` stays a
  release asset for exactly this reason.
- **Daemon:** `sagemcom-daemon uninstall` stops the service and removes the unit/plist; the config
  and logs are left for inspection. A downgrade of the binary does not rewrite `config.toml`; an
  unknown key or a newer `schema_version` introduced by a newer version fails validation at startup
  (exit 8), which is the fail-loud behaviour, not a silent default.
- A rollback is a forward action through CI. A manual rebuild uploaded by hand is not a release.

---

## 13. Keeping this file true, and the recorded gaps

This document changes in the same PR as the workflow it describes. A job rename, a new secret, a
runner-label change, a tool pin bump, or a new artifact updates this file in that PR — a doc that has
quietly diverged is how a required check rots.

Recorded gaps and decisions:

- **Resolved — test-category schedule.** `DESIGN.md` §15.3 was amended to match this document; the
  `coverage` job merges `-P unit` and `-P functional` into one report, and `-P integration` resolves
  to the same `kind(test)` set (`CI-AND-RELEASE.md` §4.9). The vendored `CODINGSTANDARDS-RUST.md`
  forbids a separate CI integration job, so none is added.
- **OPEN — arm64 GitHub-hosted runner.** The `ubuntu-24.04-arm` label is not yet confirmed for this
  account. Confirm it before the first release, or provide a self-hosted `[self-hosted, linux, ARM64]`
  runner. The build must be native arm64; a cross-build is not a substitute.
- **OPEN — build-image digest and `cargo-deb` version.** The `ubuntu:22.04` digest and the
  `cargo-deb` version are not yet chosen. Both are required `vars`; `prepare` rejects an unpinned
  value. Record both values here.
- **OPEN — `minisign` version.** The version is the distro package, not a pin. Record the version
  printed by the first release job.
- **OPEN — macOS minimum OS version.** Not declared. The `.pkg` enforces `arm64`; it does not yet
  carry an `os-version min`. Decide before the first public release; do not guess a floor.
- **OPEN — `CHANGELOG.md`.** It does not exist and is not required at v0.1.0. Release notes come
  from `--generate-notes` plus §10. Adding a CHANGELOG is a documentation decision, not a CI gate.
- **Resolved — `scripts/validate-rust.sh`.** The one-command wrapper exists and runs the §11 list.
  Every command above is otherwise a description of the current tree.
- **OPERATOR ACTION — `packaging/minisign.pub`.** The operator generates the minisign key pair and
  commits the public key. `MINISIGN_SECRET_KEY` is a repository secret. The public key is not in the
  tree today.
- **OPERATOR ACTION — apt-repo `APT_SIGNING_KEY`.** The operator generates the repository GPG key and
  stores its private half as the `APT_SIGNING_KEY` secret. The public keyring is exported by
  `apt-repo.yml` at publish time; it is never committed. GitHub Pages must be enabled for the
  repository and the `github-pages` environment must exist.
- **PLANNED — cask bump.** `publish` rewrites `Casks/sagemcom.rb` on a tag and opens the cask PR; no
  release has run it yet. The cask gate itself is live in `gate.yml` (`cask`).
- **UNEXECUTED — release dry run.** No `workflow_dispatch` rehearsal of `release.yml` has run. The
  first rehearsal is still owed.
- **PLANNED — release guards.** The `Gate success` check-run lookup in §6.2 has not run against a tag
  or a rehearsal yet.
