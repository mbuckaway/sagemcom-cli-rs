# Walking-skeleton record — RE0 end-to-end read

| Field | Value |
|---|---|
| Task | RT19 |
| Status | `PASS` |
| Date | 2026-12-06 |
| Branch | `topic/re0-walking-skeleton` at `de57ec6` |
| Host | `Darwin 27.3.0 arm64` (macOS, Apple Silicon) |
| Toolchain | rustc/cargo 1.100.1 (from `rust-toolchain.toml`) |
| Coverage toolchain | `nightly-2026-11-05` |
| Python | 3.15.2 (probe scripts only) |
| Test | `walking_skeleton_get_roundtrip` |
| Decision unblocked | `RFR-74` — repository documentation |
| Blocking | none |

The walk runs the built `sagemcom` binary through one read of
`Device/DeviceInfo/SerialNumber` against an in-process fake modem on loopback. The run uses the real
`reqwest` transport and the real SHA-512 digest code. The reply is the committed `xpath_value`
fixture, and the process writes compact JSON plus one newline to stdout with exit 0.

The record below states what was built, the literal commands and their results, and the limits of
the slice.

## 1 The layers the slice crosses

One read crosses nine layers. Each layer is a real crate path in this workspace, not a stub.

| Layer | Path | What it does in the slice |
|---|---|---|
| CLI parse | `crates/sagemcom-cli/src/cli.rs` | `clap` root with global flags and the `get <xpath>` subcommand |
| Config resolution | `crates/sagemcom-cli/src/config.rs` | flags, then environment, then `.env`, then `cli.toml`, then defaults |
| Client | `crates/sagemcom-api/src/client.rs` | `login()` then `get_value_by_xpath()` |
| SHA-512 envelope | `crates/sagemcom-api/src/auth.rs`, `transport.rs`, `session.rs` | password, credential and auth-key digests, plus the compact `Envelope` and `WireAction` JSON |
| Transport | `crates/sagemcom-api/src/transport.rs` | `reqwest` form POST `req=<json>`, 15 s total timeout, redirects off, rustls TLS |
| Fake modem | `crates/sagemcom-cli/tests/support/mod.rs` | `axum` on `127.0.0.1:0`, decodes the form, dispatches one fixture, records the request |
| Reply | `crates/sagemcom-api/src/client.rs` | decodes the single-key value |
| Output | `crates/sagemcom-cli/src/output.rs` | compact JSON plus one newline on stdout |
| Exit | `crates/sagemcom-cli/src/exit.rs`, `main.rs` | maps the result to the process exit code |

The run sends two requests. The first is `logIn` with `id: 0`, `session-id: 0` and `priority: true`.
The second is `getValue` with `id: 1`, `session-id: 12345` and `priority: false`. Each request has
one action. The auth key of each request is a 128-character lowercase hexadecimal SHA-512, and the
test recomputes it from the envelope's own fields.

## 2 Commands and literal results

Every command below ran on the host in the table. The exit code is the process exit code.

| Command | Exit | Observed result |
|---|---|---|
| `cargo build --locked` | 0 | `Finished dev profile ... in 1.68s` |
| `cargo nextest run -P unit --locked` | 0 | `164 tests run: 164 passed, 0 skipped` |
| `cargo nextest run -P integration --locked` | 0 | `24 tests run: 24 passed, 0 skipped` |
| `cargo nextest run -P functional --locked` | 0 | `24 tests run: 24 passed, 0 skipped` |
| `cargo nextest run -P functional -E 'test(=walking_skeleton_get_roundtrip)' --locked` | 0 | `1 test run: 1 passed, 23 skipped` |
| `cargo fmt --all --check` | 0 | no output |
| `cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings` | 0 | `Finished dev profile`, no warning |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | 0 | generated `target/doc/sagemcom_api` and two other crates |
| `cargo test --doc --workspace --locked` | 0 | `0 passed; 0 failed` (no doc tests) |
| `cargo +nightly-2026-11-05 llvm-cov nextest -P unit --locked --branch --ignore-filename-regex 'src/main\.rs$' --fail-under-lines 90` | 0 | 164 tests passed, line coverage 93.52% |
| `cargo +nightly-2026-11-05 llvm-cov report --branch --json --output-path target/llvm-cov.json` | 0 | wrote `target/llvm-cov.json` |
| `jq -e '.data[0].totals.lines.percent >= 90 and .data[0].totals.branches.percent >= 90' target/llvm-cov.json` | 0 | `true` |
| `cargo deny --locked --config deny.toml check` | 0 | `advisories ok, bans ok, licenses ok, sources ok` |
| `cargo audit` | 1 (host cache) | the host advisory cache was malformed (see below) |
| `cargo audit --db ~/.cargo/advisory-db/advisory-db-3157b0e258782691 --no-fetch` | 0 | loaded 1617 advisories, scanned 193 dependencies, no vulnerability reported |
| `cargo machete` | 0 | `didn't find any unused dependencies` |
| `cargo hack check --rust-version --workspace --all-targets --locked` | 0 | rustup ran `1.88` on all three crates |
| `./scripts/fixtures-verify.sh` | 0 | `OK: 11 fixtures verified` |
| `gitleaks dir docs/spikes --config .gitleaks.toml --no-banner` | 0 | `no leaks found` |

The `-P integration` and `-P functional` profiles both use `default-filter = "kind(test)"`
(`.config/nextest.toml:9-15`), so each selects the same 24 tests. The two profiles exist for later
epics, when the integration and functional sets diverge.

### 2.1 The default profile selects no test

`cargo nextest run --locked` with no profile exits 4 with `error: no tests to run`. The nextest
default filter is `none()`, so the run selects zero tests across zero binaries. A profile is always
required for a real run.

This corrects the task sheet's loose "green `cargo nextest run`" wording. The gate commands name a
profile.

### 2.2 `cargo audit` note

`docs/CI-AND-RELEASE.md` §11 previously wrote `cargo audit --locked`. The installed `cargo-audit`
0.23.0 rejects `--locked` with exit 2 and prints `error: unexpected argument '--locked' found`. The
working command is `cargo audit`, and RT123/RT125 corrected every gate block to it.

On this host, `cargo audit` also fails with exit 1 because `~/.cargo/advisory-db` holds a stale
partial clone. The run above used the valid database already present at
`~/.cargo/advisory-db/advisory-db-3157b0e258782691` through `--db`. On a fresh host, `cargo audit`
fetches the database and runs without the `--db` flag.

The README records `cargo audit` as the gate command.

## 3 Coverage

The `-P unit` run with `--ignore-filename-regex 'src/main\.rs$'` observed these totals:

| Metric | Observed | Gate |
|---|---|---|
| Lines | 93.52% (633 lines, 41 missed) | at least 90% |
| Branches | 95.00% (40 branches, 2 missed) | at least 90% |
| Functions | 92.92% (113 functions, 8 missed) | reported only |
| Regions | 92.62% (664 regions, 49 missed) | reported only |

The per-file table showed `sagemcom-api/src/auth.rs`, `errors.rs`, `session.rs`,
`sagemcom-cli/src/config.rs`, `exit.rs` and `output.rs` at 100% line coverage. The two lowest files
were `sagemcom-cli/src/cli.rs` at 55.00% lines and `sagemcom-api/src/client.rs` at 94.44% lines. The
`cli.rs` gap is the async path that only the functional and walking-skeleton tests cover.

The bare `llvm-cov report` command writes `target/llvm-cov.json` without the ignore filter. That file
reports 90.24% lines, 90.48% branches and 42 branches, because it includes `src/main.rs`. Both forms
pass the 90% gate. The sheet's coverage protocol excludes `src/main.rs`, so this record quotes the
93.52% / 95.00% / 40-branch totals.

## 4 What the walk proves

- The real binary runs the whole slice with no test-only path. `walking_skeleton.rs:128-146` starts
  the built `sagemcom` binary, and only `SAGEMCOM_PASSWORD` is set in its environment.
- The real `reqwest` transport sends the legacy `req=<json>` form to `POST /cgi/json-req` over TCP.
- The SHA-512 digest is correct. The test recomputes the auth key from the recorded `id`, `cnonce`
  and server nonce, and the two values match for both requests.
- The envelope carries the expected session fields. `logIn` sends `session-id: 0` and
  `priority: true`. `getValue` sends `session-id: 12345` and `priority: false`.
- The client nonce stays below 500,000, the oracle's exclusive upper bound.
- The reply path is live. The process prints `"UP"` plus one newline (5 bytes), writes nothing to
  stderr, and exits 0.
- The fake modem records exactly two requests, one `logIn` and one `getValue`, in arrival order.

## 5 What the walk deliberately does not prove

- **No live modem.** Every socket is on `127.0.0.1`. No test or probe opens a non-loopback address.
- **No reboot path.** RE0 has no reboot code at all. RT06 was a send-nothing shape probe.
- **No REST control plane.** The daemon has a manifest and a stub `main.rs` only.
- **No typed models.** The reply is the single-key `serde_json::Value`. `models.rs` does not exist.
- **No writes.** The only subcommand is `get`.
- **No output selector.** There is no `-o` or `-o json` flag. stdout is compact JSON only.
- **No daemon behaviour.** There is no control socket, no poll loop and no service unit.
- **No retry policy and no logout** in this slice. `logout()` exists in the client but the walking
  skeleton does not call it.
- **No real-device TLS.** The fake modem speaks plain `http` on loopback. The `--ca-cert` and
  `--insecure` flags are wired but untested against a device.

## 6 Fake-modem loopback guarantee

The fake modem binds `127.0.0.1:0` and reads the ephemeral port from the listener
(`tests/support/mod.rs:29,194-196`). The bind address is the constant `LOOPBACK`, so the harness
cannot listen on a routable interface.

The walking test passes `modem.url()` as `--host`, which is `http://127.0.0.1:<port>`. The test
clears the environment before it starts the binary, so no ambient host or credential leaks into the
run.

`walking_skeleton_fails_on_digest_drift` proves the digest check is live, not a passthrough. The test
turns on `require_valid_auth_key("admin", TEST_PASSWORD)`. It then sends one correct `getValue`
envelope and one envelope with a single nibble of the auth key changed. The correct envelope returns
HTTP 200 with the `xpath_value` body. The drifted envelope returns HTTP 401 with an empty body.
Without a live digest check, both envelopes would return 200.

## 7 Reproduce

Run the one test:

```sh
cargo nextest run -P functional -E 'test(=walking_skeleton_get_roundtrip)' --locked
```

Expected: one test run, one passed, 23 skipped, exit 0.

Run the full functional profile to include the negative digest-drift test:

```sh
cargo nextest run -P functional --locked
```

Expected: 24 tests run, 24 passed, exit 0.

## 8 Status and blocking

The slice is `PASS`. No layer of the mocked read is missing, and the coverage gate is above 90% on
lines and branches.

The live read against the operator's modem is RT18 and remains operator-only. No agent runs the live
mode. The redacted transcript lands under `docs/captures/` from the operator.

## 9 Post-merge note (2026-12-06)

The counts above were measured at `de57ec6`, before the RE0 squash. On merged `main`
(`1c96b12` + the RE1 docs-only branch) the same commands observe **185 unit tests** and
**25 functional tests**, and the unit coverage gate reports **94.77% lines / 97.62% branches**
(42 branches). The `functional` profile selects the same `kind(test)` set as `integration`
(`.config/nextest.toml`); both are local profiles, not part of the CI merge gate.
