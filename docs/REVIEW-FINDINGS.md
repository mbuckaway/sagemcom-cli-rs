# REVIEW-FINDINGS.md — adversarial review of the plan-create doc set

Round: post-generation adversarial review (2026-12-06), three reviewers — cross-doc consistency /
build-gate, parity-coverage / security / never-reboot-hard-rule, and a completeness critic. Surface:
everything under `docs/` plus the source plan.

Reconciliation pass: 2026-12-06 (same round). The decided items are applied inline; this register is
the current state, not a pre-edit snapshot.

## Verdict
- **Structure complete:** 16 epics × (12-section sheet + execution prompt), **127 tasks** (126 + the
  letter-suffixed `RT11A`), 75 `RFR` entries, **156 parity oracle rows** + 40 daemon self-spec rows
  (+1 explicitly non-oracle CLI TLS row); WBS-100% verified; the parity gate is honestly **CLOSED**
  (0 `match`).
- **Cross-document drift is reconciled** for every item in the decision set below. One item remains
  `OPEN:` because it was not in this pass's decision set (`publish = false`); the
  `Session.request_id` item is closed below. Neither is silently deferred.
- The former **P0 merge-gate** conflict is resolved: `CI-AND-RELEASE.md` remains the authority and
  `PROJECTPLAN.md` / `DESIGN.md` / `PARITY.md` now carry the same gate definition (unit-only merge
  gate; functional/integration local release gates).

## Dispositions

### Created in this change
- `docs/REVIEW-FINDINGS.md` (this file) — was a P0-Missing required output.
- `docs/LICENSING.md` — was a P1-Missing required deliverable (MIT notices + `gui_xpaths.json`
  provenance).
- `docs/spikes/00-index.md` — was a P1-Missing artifact (maps the 4 recorded SPIKEs to the 7 RE0.P0
  probes; flags `07-fixture-manifest.md` as OPEN).

### Edited inline (reconciled in this pass)

**Gate definition and coverage**
- `PROJECTPLAN.md:1532–1540` — §5.1 coverage is `--branch` + `branches.percent ≥ 90`; added the
  merge-gate vs release-gate rule (`-P unit` in CI; functional/integration local release gates).
- `PROJECTPLAN.md:1553–1557` — §5.2 gate list now runs `nextest -P unit`, adds `cargo test --doc`,
  and names `scripts/parity-tests-verify.sh`.
- `DESIGN.md:1054–1058` — §15.3 amended to unit-only CI, branch coverage, doctest.
- `PARITY.md:194` — §2.3 `match` may name a `-P unit` test **or** a `-P functional`/`-P integration`
  local-release-gate test.
- `CI-AND-RELEASE.md:293–307` — §4.9 no longer records a `DESIGN.md` conflict; §13 (`:953–957`) is
  now `Resolved — test-category schedule` (unit-only merge gate).
- `PROJECTPLAN.md:1512–1521` — RT123 owns the `scripts/parity-tests-verify.sh` drift wiring (the
  script itself landed in RE14); `CI-AND-RELEASE.md:286` records the same owner.

**Coverage metric**
- `PROJECTPLAN.md:1532` and `DESIGN.md:1056` — replaced `--fail-under-regions` with
  `--branch` + the `branches.percent ≥ 90` assert; `CI-AND-RELEASE.md` §4.5 already used it.

**Invented host verbs**
- `PROJECTPLAN.md:1121` — RT71 now implements only `host show IDENT`.
- `epic-task-sheets/07-RE7-cli-read-surface.md:96,100,223` — `host show` only; RFR row fixed.
- `DESIGN.md:817` — `host` leaves are `show, rename, set-type, forget`.
- `execution-prompts/07-RE7-cli-read-surface.md:56` — `host show`.

**API `logout()` ownership**
- `PROJECTPLAN.md:574,756` — RFR-1 now lists RT13, RT18, RT32; RT13 owns
  `Client::logout` / `api_logout_legacy`.
- `epic-task-sheets/00-RE0-walking-skeleton.md:267–281,377` — RT13 build and RFR-trace updated.
- `PARITY.md:233` — the `logout` row names the legacy/REST owners.

**Reboot-cap caveat**
- `DESIGN.md:638` — §10.3 states the cap is in-memory and **per daemon lifetime**.
- `runbooks/daemon-install.md:28–34,251–257` — absolute "12 per rolling 24 h" removed; caveat stated.
- `ARCHITECTURE.md:83` and `PROJECTPLAN.md:1627` — qualified "per daemon lifetime".

**Byte tiers on unproven float rows**
- `PARITY.md:350` (`set`), `:351` (`add`), `:353` (`rpc` command), `:376` (`host show`),
  `:483` (`-o json`), `:485` (`jsonl`) — downgraded `byte` → `semantic` with "float repr unproven
  (RT04 corpus); promote after the corpus passes". The raw-action `rpc` primitive (`:525`) stays
  `byte`: its contract is the action shape, not a float-bearing value.

**Control-plane bodies and `config set`**
- `DESIGN.md:765–795` — added the `POST /v1/check` result body, the partial `PUT /v1/config`
  object shape, the 202 reboot response, and the 200-then-unlink stop response.
- `DESIGN.md:839` — `daemon config set KEY VALUE` grammar (dotted `section.key`, type-coerced).

**TLS flags**
- `DESIGN.md:817–826,924` — `--ca-cert <path>` / `--insecure` added to the global flags and
  `cli.toml [tls]`.
- `PROJECTPLAN.md:744,611` — new task RT11A plus its RFR-38 trace.
- `PARITY.md:502–507` — distinct target-only CLI TLS row (excluded from the 156 oracle total).
- `epic-task-sheets/00-RE0-walking-skeleton.md:236–250`; `execution-prompts/00-RE0-walking-skeleton.md:118`.

**Doctest**
- `CI-AND-RELEASE.md:195` and `:889` — `cargo test --doc --workspace --locked` added to the `docs`
  job and the local gate.

**Metadata and consistency**
- `PARITY.md:346,929` — `gui_xpaths.json` count `3,421` → `3,419`.
- `PROJECTPLAN.md:1260` and `epic-task-sheets/10-RE10-daemon-ladder-inputs.md:37` — `13 fields` →
  `11 fields` + separate unknown-key/password-source validation rows.
- `PARITY.md:360` — `wan` field `link_up_s` → `last_change_secs`.
- `docs/architecture/fig-07-control-plane.mmd:35` — `/v1/reboot` response `202 or 200 JSON` → `202 JSON`.
- `PROJECTPLAN.md:788,1000,1330,1418`; RE0/RE4/RE11/RE14 sheets; `00-README.md:15` — `PINS.md §5.x`
  citations replaced with `PARITY.md §5.4–§5.7`.
- `runbooks/daemon-install.md:28–34` — rules 4 and 5 no longer contradict: the operator installs and
  starts; an agent may inspect config but never start a rebooting ladder.
- `PROJECTPLAN.md:508`; `epic-task-sheets/14-RE14-parity-cutover.md:29`;
  `execution-prompts/14-RE14-parity-cutover.md:65` — "mostly green" → "every feeder green".
- `source-inventory.md:51–74` — the four model field sets are enumerated (`Device` 37,
  `DeviceInfo` 37, `PortMapping` 19, `SpeedTestResult` 6).
- `ARCHITECTURE.md:80` — "session id never plaintext" scoped to password/auth-key; session id/nonce
  live only in the 0600 cache and the oracle-parity `login` output.
- `DESIGN.md:560,710` and `PARITY.md:790` — `control.socket_path` parent must be 0700 and
  daemon-uid-owned (created 0700 if missing) before bind.
- `DESIGN.md:863` and `PARITY.md:475` — `system logs --save` writes mode 0600 and passes the
  redaction pass.
- Task-count references (`PROJECTPLAN.md:26,1486,1502,1695`; `docs/README.md:13`) — 126 → 127, with
  RT11A as the addition.

### Closed since this review
- **`Session.request_id: u32` vs the oracle's `-1` after logout — CLOSED.** The merged
  `SessionState.request_id` is `i64` and stores the `-1` logout sentinel, so `Client::is_logged_in`
  tests `id > 0`; `DESIGN.md` §12.7 and `PARITY.md` §3.2 `session state` agree. Evidence:
  `client.py:96-98,583-585`; `crates/sagemcom-api/src/session.rs`.

### OPEN (not in this pass's decision set)
- **`publish = false` scope.** `DESIGN.md` §1 and `PROJECTPLAN.md` RT08 must agree on whether it is
  on the API crate only or all three members. Owner: workspace/CI owner.

### BLOCKING
None new. The seven carried `BLOCKING:` contracts in `PARITY.md` §7.3 (REST hardware, two
fixture-less models, WanStatus xpath set, float corpus, `gui_xpaths.json` provenance, pyhumps
acronyms, live reboot) remain the plan's real external blockers and are unchanged by this pass.

## Over-engineering check
None beyond the recorded OPENs. The set keeps one primitive + policy flags, a single `commands`
module, a static plist template (no `plist` crate), REST (not gRPC), and the mandated three-crate
workspace. The TLS flags reuse the existing `reqwest`/rustls builder; RT11A adds no new layer.

## Implementation Plan check
`PROJECTPLAN.md` carries 16 epics / 34 phases / 127 tasks with Owner + Exit and WBS-100%. The former
P0 merge-gate conflict is resolved, so RE15 no longer waits on that decision.

## Confidence
≈ 92% — the doc structure is complete, the gate is honestly closed, and the decided cross-doc
reconciliations are applied. The one remaining `OPEN:` item is narrow and owner-assigned; resolving
it lifts this above 95%.

## Epic reviews

Post-merge audits of the implemented epics. Each entry records the findings and where they were
fixed.

### RE6 (47acebf)

The RE6 audit found nine defects; all are fixed in RE7 Phase 0 (this PR).

- **M1 — error envelope `type`/`message`/`code`.** The stderr envelope carries `type` `auth`/`router`,
  the message, and the `code`/`xpath` extras with the raw router description.
- **M2 — logout failure path.** A failed `logOut` is swallowed, the cache is cleared first, and
  `{"ok":true}` exits 0, matching `client.py:237-243`.
- **M3 — cache `expect`.** The production `expect` in the cache path is removed.
- **M4 — stale renderer citations.** `PARITY.md` §4.4 cited the deleted `render_json` and a
  `render_pretty` that never existed; both rows now cite `output.rs::render`.
- **M5 — stale status board and RE6 sheet.** RE6 still read `in-progress` / `PR pending` after the
  merge; both now record `merged` at `47acebf`.
- **M6 — missing register sections.** This file and `rust-review-findings.md` had no RE6 entry; both
  are added in this PR.
- **M7 — DESIGN `is_logged_in` sentence.** `session id != 0` is corrected to `> 0`, with the `-1`
  logout sentinel as the reason.
- **M8 — README/AGENTS staleness.** README still described the walking skeleton and "no `-o`
  selector"; AGENTS still said "once generated". Both are corrected.
- **M9 — fake-modem single-fixture harness.** The functional suite could exercise only one `getValue`
  reply; the harness now maps a reply per xpath and keeps the fallback.

### RE13 (b9df370, PR #30)

P1 only; P2 (the operator install) is the open packaging gate.

- **R13-1 — plist `Umask` was decimal 77.** `launchd.plist(5)` requires a decimal integer; `077` is
  parsed as decimal 77 (umask `0o115`). Fixed to `<integer>63</integer>` (`0o077`) in the template,
  the golden and the assertions, and documented in `CI-AND-RELEASE.md` §7.2 and `ARCHITECTURE.md`
  §8.1.
- **R13-2 — `init` mode was umask-dependent.** The file is now `set_permissions(0o644)` after
  creation and after `--force`; `config_init_sets_mode_0644` and
  `config_init_force_resets_the_mode_to_0644` pin it.
- **R13-3 — a relative `--config` was embedded verbatim.** It is resolved against the working
  directory before substitution.
- **R13-4 — non-atomic write could follow a planted symlink.** The service file is written to a temp
  name and renamed; control characters are rejected, XML is escaped and the unit arguments are
  quoted.
- **R13-5 — Linux uninstall reloaded systemd before removing the unit.** The order is disable →
  remove → `daemon-reload`; uninstall also stops when the file is already absent.
- **R13-6 — status and parity bookkeeping.** RE13 was still `in-progress` after `b9df370`; it now
  reads `blocked (P1 merged)` and the board records the P2 blocker.

### RE14 cutover audit (2026-12-10)

Scope: the committed tree at `b9df370` plus the RE14 branch. Re-derived from `docs/PARITY.md`, not
copied from the earlier totals.

**Gate totals (re-derived).**

| Matrix | Rows | `match` | `fixed` | `mismatch` | `unverified` |
|---|---:|---:|---:|---:|---:|
| Oracle (API 47 + CLI 109) | 156 | 138 | 5 | 0 | 13 |
| Daemon self-spec (§6) | 40 | 39 | 0 | 0 | 1 |

`156 = 138 + 5 + 0 + 13` and `40 = 39 + 0 + 0 + 1`. `parity-tests-verify.sh` parses 197 rows (the
196 above plus the explicitly non-oracle CLI TLS row): **183 match/fixed, 14 unverified, 0 errors**.

**The 14 unverified rows and why.**

- Oracle (13): `login`, `logout` (REST half needs hardware), `get_port_mappings`, `PortMapping`
  (synthesized only), `get_logs` (shape only), `reboot`, `run_speed_test`, `system reboot` (live
  only), `get_wan_status`, `WanStatus` (no typed oracle method), REST `/api/v1`, the REST cookie,
  `ApiMode::AUTO` (REST half mocked).
- Daemon (1): the policy Kani row; the harnesses exist, the nightly lane is RE15.

**Carried blockers (`PARITY.md` §7.3, authoritative).**

| # | Blocker | Status |
|---|---|---|
| 1 | REST `/api/v1` hardware | open |
| 2 | `PortMapping` live capture or named exclusion | open |
| 3 | `SpeedTestResult` oracle | closed 2026-12-08 as `fixed` (RD-1/RD-3) |
| 4 | `WanStatus` xpath set | closed 2026-12-06 (RE4) |
| 5 | byte float corpus | closed 2026-12-07 (RT04); float surfaces are `semantic` |
| 6 | `gui_xpaths.json` provenance | closed 2026-12-07 (RT05); `paths` is RD-9 |
| 7 | pyhumps acronyms | closed 2026-12-06 (RT03) |
| 8 | live reboot acceptance | open (operator-only) |
| 9 | RE13.P2 operator install (added by RE14) | open; PARITY §8 item 7 unmet |
| 10 | policy Kani row (added by RE14) | open; RE15/RT123 |

**No-agent-reboot sweep.** `grep -RIn reboot crates/ scripts/ .github/` matches 621 lines in 39
files (34 under `crates/`, 4 under `scripts/`, 1 under `.github/`; 704 word occurrences). Every match
is one of: a fake or simulated transport (the fake modem/fake daemon, `FakeClient`), a `--dry-run`
shape, a mock-client assertion, a config/state field name (`last_reboot`, `reboot_cooldown_secs`),
the production actuator (`SagemcomClient::reboot` called from the scheduled loop and the `/v1/reboot`
handler; `system reboot` gated by `--yes`), or an operator script
(`scripts/operator/{reboot-acceptance,daemon-acceptance}.sh`) that refuses `AGENT=1`/`CI=1` and
requires `--i-am-the-operator`. No test target is non-loopback. The CI guard (`gate.yml:18-34`)
finds no `live_reboot` identifier.

**Vendor pins.** `vendor/python-sagemcom-api` = `3759c4c7c9d17a7d104587655f59173128aa16d1`,
`vendor/saltrouter-cli` = `2a1303c0e5c1b9fd779a87623be5ab954aae6255`; both match `docs/PINS.md` and
the manifest. `vendor/python-sagemcom-api/uv.lock` is locally modified by a `uv sync` (`revision`
3→5 and the editable version 1.5.0→1.6.0 only); the pin commit is unchanged, and no re-capture is
performed.

**Ledger.** `docs/PARITY-LEDGER.md` is generated by `scripts/parity-tests-verify.sh --write` (which
refuses a dirty `PARITY.md`, so the line numbers and the attribution agree); a second `--write` is
byte-identical and `--check` is clean. The `PR` column is the newest commit touching the row's line
in the committed `PARITY.md`: `#N` when that commit is a released squash commit, `local` when the
row was last touched on the current branch. It never falls back to an older PR.

**Verdict: NOT GREEN.** The cutover gate stays closed on the five open blockers above (REST,
PortMapping, the live reboot, RE13.P2 and the Kani row); the other five carried items are closed by
evidence. RE14 does not
claim a cutover, does not flip an `unverified` row, and does not run a reboot. RE15 owns the Kani
lane, the `drift` job wiring and the live acceptance; the operator owns RE13.P2, the live reboot and
any REST or PortMapping capture.

### RE15 release audit (2026-12-10)

Scope: the tree at `82beb2e` and the RE15 branch. The release shape is a Developer ID-signed,
notarized macOS `.pkg` (binaries, service templates, `LICENSE`, `README.txt`,
`daemon.toml.example`) inside a signed, notarized `.dmg`, plus arm64/amd64 Ubuntu `.deb`,
`SHA256SUMS` and `SHA256SUMS.minisig`. The `.tar.gz` and installer bootstrap are dropped.

**Live blocker.**

- `BLOCKING: release dry run — the operator must populate the vars
  (DEVELOPER_ID_APPLICATION_IDENTITY, DEVELOPER_ID_INSTALLER_IDENTITY, APPSTORE_API_KEY_ID,
  APPSTORE_API_ISSUER_ID, BUILD_IMAGE_UBUNTU, CARGO_DEB_VERSION) and secrets
  (APPLE_SIGNING_CERTIFICATES_P12, APPLE_SIGNING_CERTIFICATES_PASSWORD, APPSTORE_API_PRIVATE_KEY,
  MINISIGN_SECRET_KEY), generate and commit packaging/minisign.pub, then run the pre-release dry run.
  No agent may push the tag.` Owner: operator. RE15 therefore reports
  `blocked (P2 dry run unexecuted)`; the P2 Exit is not met. The in-repo guards and scripts are
  proven locally; the signing, notarization and round-trip legs are not claimed.

### RE15 ID integrity (2026-12-10)

Re-derived from the tree, not copied:

- Task ids: RT01–RT126 plus the letter-suffixed `RT11A` — 127 unique definitions, no duplicate, no
  gap; each appears under exactly one `#### REn.Pm` parent (WBS 127/127 = 100%).
- Requirement ids: `RFR-0`–`RFR-74` — 75 unique rows in `PROJECTPLAN.md` §4.0, ascending, each
  naming at least one task.
- Epic ids: `RE0`–`RE15` — 16 epics, 34 phases.
- Pairs: 16 sheets and 16 prompts, 1:1 on the same `RTnn` sets in the same order (checked pairwise).
- `docs/00-README.md` index and status board agree with the sheet statuses.

**ID-integrity row: GREEN.** The only open item is the release-dry-run blocker above, which is not
an id defect.

### RE15 five-way review (2026-12-10)

Standards, security, performance, simplicity and test reviewers read `main...HEAD` and the two
negative CI runs. Dispositions:

**Fixed in this PR.**

- `release.yml`: `deb_version` now replaces every hyphen and is passed to `cargo deb --deb-version`;
  a non-`v*` tag fails `prepare`; the check-run query uses `filter=latest`; publish's idempotency
  check no longer breaks under `pipefail`; `LIVE_ACCEPTANCE_SHA` reaches the notes through `env`;
  build/integrity checkouts set `persist-credentials: false`; the keychain, `.p12`, `.p8` and
  minisign key are removed on an `if: always()` step; `promote` verifies the draft assets before it
  flips the release public.
- `.deb`: a Debian changelog (fixes the `no-changelog` error) and a reasoned
  `no-manual-page` override are shipped.
- The no-skip guard catches `#[ignore = "reason"]` (pattern `#\[[[:space:]]*ignore\b`) in the gate,
  the docs and the local script; the local script also runs the live-reboot grep it was missing.
- `kani.yml` runs one harness per invocation (nine daemon proofs plus the API proof) and takes the
  toolchain from `rust-toolchain.toml`.
- `gate.yml` cancels a superseded run for the same ref.
- `release-guard.sh`'s selftest now asserts the semver failure message, and the member-version check
  fails closed when no member manifest matches.

**Carried as OPEN, with reasons.**

- Actions are pinned to major tags, not commit SHAs (`actions/checkout@v4` et al.). Repo-wide
  practice; a SHA-pinning policy is its own change.
- No dependency cache, and `drift` recompiles to enumerate testcases. CI cost, not correctness; a
  cache key and a `--list-dir` hand-off are follow-up work.
- The signing jobs have no protected `environment:`. That is a repository setting; the release
  runbook's checklist now requires it before the first real run.
- The minisign public key is committed in the same repository it signs. The runbook now requires the
  key fingerprint in the release notes and an out-of-band comparison.
- `parity-tests-verify.sh` does not resolve tests for `unverified` rows, and the ledger is generated
  but not compared. Both rows are blockers by design; hardening the checker is a separate task.
- The package declares no minimum macOS version, and a prerelease `.deb` needs its own changelog
  entry at that tag. Both are recorded in the runbook.
- The local `cargo audit` failed once on a malformed `~/.cargo/advisory-db` cache; the CI
  `supply-chain` job is green, and the local fix is to refetch the cache.

### Live reboot acceptance (2026-12-11, `v0.9.0-rc.1`)

Candidate: `01cf9e1` (`v0.9.0-rc.1`), operator onsite. The first run used the notarized rc1 binary
from the published pkg; the fixes were then re-tested with the local release build from this branch.

Result: **PASS**. One reboot request per run (`system reboot --yes` returns `XMO_RESET_ERR`; the link
drops by design and is never retried). Final run: the modem dropped 26 s after the request, answered
HTTP again 123 s in, WAN reported `UP` 28 s after that, `RebootCount` went 6 → 7, `UpTime` was
112 s, and the internet probe returned `204`.

Defects found and fixed:

- `sagemcom login` restored the cached session and posted a login that still carried it; after a
  reboot the modem rejected it (`XMO_INVALID_SESSION_ERR` / no session id). `login` now calls
  `Client::forget_session()` first; `--no-cache login` was already green.
- The wrapper polled `login` with that stale cache and parsed lowercase `reboot_count`/`up_time`, so
  it never saw recovery and printed empty values. It now proves the reboot actually dropped the link
  (poll until the first failure), then waits for HTTP to answer (every 2 s), then for
  `wan.status == UP` (every 5 s), then reads the post-state with a short retry for a transient
  `WAN reply has no interface`.

Scope: this acceptance arms `LIVE_ACCEPTANCE_SHA` for `01cf9e1` (the rc1 candidate). A final `0.9.0`
tag on a different commit needs its own run on that exact commit.

### Live reboot acceptance (2026-12-11, `v1.0.0`)

Candidate: `391317c` (`v1.0.0`), operator onsite. Ran
`scripts/operator/reboot-acceptance.sh --i-am-the-operator` with the local 1.0.0 release build
(`SAGEMCOM_HOST=192.168.2.1`, `SAGEMCOM_USER=admin`, password from the env).

Result: **PASS**. One reboot request (`system reboot --yes` returned `XMO_RESET_ERR`; the link drops
by design and is never retried). Pre-state `RebootCount=7`, `UpTime=12726 s`; the modem dropped 25 s
after the request, answered HTTP again 120 s in, WAN reported `UP` 9 s after that, and the post-state
was `RebootCount=8`, `UpTime=112 s`, `wan=UP`, probe `204`.

Scope: this arms `LIVE_ACCEPTANCE_SHA` for `391317c`, the v1.0.0 tag commit.

### Delivery verification (2026-12-11, `v1.0.0`)

- GitHub release `v1.0.0` (final) published `sagemcom-1.0.0.pkg`/`.dmg` and
  `sagemcom_1.0.0_{amd64,arm64,armhf}.deb` with `SHA256SUMS`/`SHA256SUMS.minisig`; all release jobs
  green, including the armhf cross-build (`libc6-dev-armhf-cross` added in #47) and both round-trips.
- The apt repository on GitHub Pages published the `stable` suite for all three arches
  (`apt-repo.yml`, dispatched for `v1.0.0`), and `curl -fsSL …/install.sh | bash` installed
  `sagemcom 1.0.0` + `sagemcom-daemon 1.0.0` on the arm64 VM, then `apt-get purge` removed both.
- The armhf deb installed and ran (`sagemcom 1.0.0`-line build for rc2; `0.9.0-rc.2` shown) on
  `mark@octopi.local` (Armbian jammy, armv7l, glibc 2.35) and purged cleanly.
- The Homebrew cask on `main` records `1.0.0` with the release pkg's real `sha256`.

### Live reboot acceptance (2026-12-11, `v1.1.0`)

Candidate: `3e76874` (`v1.1.0`), operator onsite. Ran
`scripts/operator/reboot-acceptance.sh --i-am-the-operator` with the local 1.1.0 release build
(`SAGEMCOM_HOST=192.168.2.1`, `SAGEMCOM_USER=admin`, password from the env).

Result: **PASS**. One reboot request (`system reboot --yes` returned a transport timeout; the link
drops by design and is never retried). Pre-state `RebootCount=11`, `UpTime=2951 s`; the modem
dropped 32 s after the request, answered HTTP again 131 s in, WAN reported `UP` 26 s after that,
and the post-state was `RebootCount=12`, `UpTime=117 s`, `wan=UP`, probe `204`.

Scope: this arms `LIVE_ACCEPTANCE_SHA` for `3e76874`, the v1.1.0 tag commit.

### Delivery verification (2026-12-11, `v1.1.0`)

- GitHub release `v1.1.0` (final) published `sagemcom-1.1.0.pkg`/`.dmg` and
  `sagemcom_1.1.0_{amd64,arm64,armhf}.deb` with `SHA256SUMS`/`SHA256SUMS.minisig`; the release run
  (including the armhf cross-build) finished green.
- The Homebrew cask on `main` records `1.1.0` with the release pkg's real `sha256`
  (`beff0456…e47d84`, matching the published `SHA256SUMS`).
- The 1.1.0 pkg was installed on `markhomemac`; `sagemcom --version` and `sagemcom-daemon
  --version` both report `1.1.0`.

### Daemon hot loop against a wedged modem (2026-12-12, `v1.2.0`)

Found while verifying v1.1.0 on `markhomemac`. The modem's legacy `/cgi/json-req` endpoint returned
no bytes (from this Mac and from `octopi.local`) while `GET /` answered 200, so its API needed a
power cycle. The daemon exited on the startup login failure and launchd restarted it every ~15 s
(`the daemon log showed 23:41:38, 23:41:53, 23:42:57`), which never reached the cycle loop and
therefore never counted a failure.

v1.2.0 fixes three things: only an auth rejection is fatal (network, timeout, lockout, protocol, and
unusable-modem failures keep the daemon running and retry once per interval); every modem API
request is paced in `sagemcom-api` under the transport (`RateLimited`, default 500 ms,
`daemon.api_min_interval_ms` / `--min-request-interval-ms`, `0` disables); and a modem whose TCP port
answers while its API fails with a connection error, timeout, login timeout, or TLS error is
quarantined after `failure_threshold` consecutive failures for
`daemon.stuck_modem_cooldown_secs` (default six hours, `0` disables), with no reboot attempt and no
further connection during the cooldown.

Live check on `markhomemac` with the modem still wedged, 1.2.0 pkg installed: one `starting the
daemon` line, `the startup login failed failure=Network`, `the daemon continues without a session`,
then one cycle per minute with `modem=failed`; at five failures the threshold reboot was attempted,
failed (`connection failed`), and the 1800 s cooldown started. PID `88830` stayed the same for the
whole observation — no restart loop — and `sagemcom daemon status` reported `1.2.0`,
`last_reboot.reason=threshold`, and the cooldown. The stuck/quarantine branch itself was not
observed live: from this host the modem's TCP port no longer accepts a connection, so the TCP probe
fails and the daemon correctly takes the modem-off ladder. The quarantine path is covered by the
paused-clock tests (`test_daemon_stuck_quarantine_lasts_the_configured_cooldown`,
`test_daemon_stuck_cooldown_zero_disables_quarantine`, `test_daemon_stuck_from_failed_relogin`) and
the control refusal tests.

### Delivery verification (2026-12-12, `v1.2.0`)

- GitHub release `v1.2.0` (final) published `sagemcom-1.2.0.pkg`/`.dmg` and
  `sagemcom_1.2.0_{amd64,arm64,armhf}.deb` with `SHA256SUMS`/`SHA256SUMS.minisig`; the release run
  (including the armhf cross-build) finished green.
- The first release attempt failed in `prepare` because the `Gate success` check-run for the
  squash-merged version bump had not landed yet; rerunning the job after the main-push Gate completed
  succeeded. No workflow change was needed.
- The Homebrew cask on `main` records `1.2.0` with the release pkg's real `sha256`
  (`a6bc85fe…1ec015`, matching the published `SHA256SUMS`).
- The live-acceptance release gate was retired in this release: the workflow no longer reads
  `LIVE_ACCEPTANCE_SHA`, the repository variable was deleted, and the drill is an optional operator
  run. No live reboot was performed for 1.2.0.
- The 1.2.0 pkg was installed on `markhomemac`; `sagemcom --version` and `sagemcom-daemon
  --version` both report `1.2.0`, and the daemon is running with the weekly Saturday 03:00 schedule.

### Daemon Local Network denial on macOS (2026-12-12, `v1.2.1`)

Root cause of the "modem does not answer" cycles that persisted after the v1.2.0 fix: macOS Local
Network privacy. The LaunchAgent ran `/usr/local/bin/sagemcom-daemon`, a bare binary with no bundle
identity, so the system could not prompt for or record a decision and silently denied every connect
to `192.168.2.x`. Evidence from `log show`: `nehelper: No team ID found for (bundleID:
sagemcom-daemon, name: sagemcom-daemon)` and `UserEventAgent LocalNetwork: did not find bundle ID
for UUID …` per attempt; the same binary run from a shell (inheriting Terminal's grant) worked; the
daemon had zero `ok=true` cycles in its whole log. Signing and notarizing alone changed nothing.

The fix ships a signed `sagemcom-daemon.app` inside the pkg at
`/usr/local/libexec/sagemcom/sagemcom-daemon.app` (bundle id `ca.buckaway.sagemcom-daemon`,
`NSLocalNetworkUsageDescription`, `LSUIElement`), the LaunchAgent runs its executable, and
`sagemcom-daemon authorize` launches it once in the user session through a hidden
`--authorize-local-network` mode (TCP probe, 2 s retries, 90 s budget) that writes
`<socket dir>/local-network-grant` (0600) after a real connect. The operator approved the system
prompt; the grant is per bundle id and survived the app's move from `/tmp` to the installed path.

The first v1.2.1 release run failed in the macOS round-trip: `install` resolved the service
template from the bundle prefix and could not find `/usr/local/share/sagemcom/packaging`. Fixed by
carrying the running executable separately from the rendered binary (PR #66); the draft release and
tag were recreated on the fixed commit, and the re-run passed every job including the bundle
assertions (existence, `codesign --verify --strict`, bundle id, `ProgramArguments`).

Live verification on `markhomemac` after installing 1.2.1: `sagemcom-daemon authorize` returned
`local network access granted` without a new prompt, the LaunchAgent `ProgramArguments` point at the
bundle, PID `27221` stayed stable, and every cycle logged
`ok=true link=up modem=ok wan=up sites=ok` with `wan_state: up` and the Saturday 03:00 schedule
armed. The stuck-modem quarantine remains covered by paused-clock tests only; the modem is healthy,
so no live quarantine was exercised and no reboot was performed.
