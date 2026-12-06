> Paste everything below the rule into the executing agent.

---

# Execution prompt — RE6 · CLI framework, output, config, cache and session commands

You are the executing agent for epic **`RE6`** of `sagemcom-cli-rs`. You own the `sagemcom` CLI
framework: the `clap` root and ten groups with global flags, the four-layer config resolver, the
output pipeline with five formats and oracle-exact redaction, the stderr error envelope and the 0–7
exit map, the XDG session cache with the keyed-HMAC name (RD-2), and `login`/`logout`. Why it
matters: every read leaf in RE7 and every write leaf in RE8 is a projection of this framework, and
the cache/exit/redaction contracts are user-visible safety surfaces.

This prompt is 1:1 with `docs/epic-task-sheets/06-RE6-cli-framework.md`: same `RT60`–`RT66`, same
`RFR-n` traces, same gate.

Mandates: strict TDD, tests first; `tdd-rust-writer` per task, `pr-fix-rust-writer` for fixes; 90/90
line+branch non-zero never excluded; the pinned oracle is the only source of behaviour; no agent
reboots the modem.

## Read first (in order)

1. `AGENTS.md`.
2. `docs/PROJECTPLAN.md` — §1.4 (float blocker), §2.2, §3 `RE6`, §4 `RE6` (RT60–RT66), §4.0
   (`RFR-31`–`RFR-38`, `RFR-54`), §5.1, §5.4 (coexistence).
3. `docs/ARCHITECTURE.md` — §6.2 (CLI), §8.3 (permissions), §9 (ADR-010).
4. `docs/DESIGN.md` — §12.1 (command tree), §12.2 (pipeline), §12.3 (exit codes), §12.4
   (destructive), §12.6 (`cli.toml`), §12.7 (cache).
5. `CODE_STRUCTURE.md`.
6. `docs/PARITY.md` — §2.2–§2.3, §4.2 (`login`, `logout`), §4.4 (all 17 rows), §7.1 (RD-2), §7.2
   (named exclusions: pretty/tsv/raw semantic).
7. `docs/CI-AND-RELEASE.md` — §3, §4.4–§4.5, §5, §11.
8. Source-oracle files:
   - `vendor/saltrouter-cli/src/saltrouter_cli/cli.py` (`:37` exit codes, `:59-97` root,
     `:109` formats, `:272-293` commands, `:468-484` login/logout)
   - `vendor/saltrouter-cli/src/saltrouter_cli/output.py` (`:8-21` redaction, `:95-161` render/emit)
   - `vendor/saltrouter-cli/src/saltrouter_cli/config.py` (`:6,11-25`)
   - `vendor/saltrouter-cli/src/saltrouter_cli/client.py` (`:118-182` cache)
9. Source-oracle tests:
   - `vendor/saltrouter-cli/tests/test_cli.py`
   - `vendor/saltrouter-cli/tests/test_client.py`
   - `vendor/saltrouter-cli/tests/conftest.py`
10. Standards: `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`,
    `CODINGSTANDARDS-SIMPLELANG.md`, `CODINGSTANDARDS-COPYRIGHT.md`.
11. Rules: `${HOME}/.agents/rules/global-hard-rules.md`, `coding-guidelines.md`, `git.md`;
    `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

## Mission

Deliver, in order:

1. **RT60** — root, ten groups, global flags before/after the subcommand. Trace `RFR-38`.
   Acceptance: `sagemcom --help` and all ten group helps exit 0; a trailing global flag parses; no
   stub leaf.
2. **RT61** — four-layer config. Trace `RFR-36`. Acceptance: precedence test; `.env` does not
   override env; `--password` documented as exposed.
3. **RT62** — output pipeline. Traces `RFR-31`, `RFR-33`, `RFR-34`. Acceptance: stage order;
   `--show-secrets` scope; empty render writes nothing.
4. **RT63** — error envelope and exit map. Traces `RFR-32`, `RFR-35`. Acceptance: every mapping;
   non-ASCII escaped on stderr; stdout UTF-8; code 1 unwired.
5. **RT64** — session cache. Trace `RFR-37`. Acceptance: 16-hex HMAC name; mode 0600; re-read after
   restart; missing key warns and continues; daemon never reads it.
6. **RT65** — parity suite for output/exit/config/cache. Traces `RFR-31`–`RFR-37`. Acceptance: every
   §4.4 row named; tiers marked per RT04; `TZ` pinned.
7. **RT66** — `login`/`logout`. Trace `RFR-54`. Acceptance: fake modem; byte-compared login output;
   failed login exits 3 and writes no cache.

**Epic exit.** `RE6.P1`: four-layer precedence; `SALTROUTER_*` fallback tested; no password in help
or debug. `RE6.P2`: every §4.4 row named; a non-ASCII byte test; cache 0600 + 16-hex; RD-2 green.

**Entry condition.** `RE0.P1` Exit. For `RE6.P2`, `docs/spikes/04-floats.md` must exist before any
`byte` claim on `json`/`jsonl`; if missing, stop with `BLOCKING: float tier undecided — run the RT04
corpus or obtain the decision.`

## Rules of engagement

- **Plan mode first.** Plan contents: RT60 → RT66 order; per task the failing test, files, acceptance
  command; the format/tier table; the exit map; the cache layout; the `OPEN:` list.
- **Topic branch:** `topic/re6-cli-framework`; PR-only `main`; one PR; squash-merge; delete.
- **Per-task agent tag:** all `tdd-rust-writer`; serial inside `sagemcom-cli`.
- **Do not invent APIs.** Mirror the oracle: the ten group names, `-o json|pretty|jsonl|tsv|raw`,
  `-f`, `-w`, `-n`, `--show-secrets`, `--dry-run`, `--yes`, `--config`, `--env-file`, the exit codes
  0–7, the `{"error":{...}}` envelope, the redaction suffix rule, the exempt sentinels
  `_XMO_WRITE_ONLY_` and `_XMO_UNDEFINED_WRITE_ONLY_`.
- **`OPEN:`** — `OPEN: <question> — <options> — <evidence>`; decide, record in the PR, update the
  contract in the same PR.
- **`BLOCKING:`** — `BLOCKING: <decision/dependency> — <exact decision needed>`; stop, report.
- **Reboot rule:** no reboot path in this epic. `--yes`/`--dry-run` plumbing exists, but no destructive
  command is registered until RE8. Never run `sagemcom system reboot`.

## Development standards

- Edition 2024, `resolver = "3"`, MSRV `1.88`, rustc 1.100.1; nightly `nightly-2026-11-05`.
- `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in `src/`.
- `anyhow` at the binary top level only; typed errors inside modules.
- Banned crates: `async-trait`, `chrono`, `ureq`, `plist`, `sd-notify`, `tonic`/`prost`, OpenSSL.
  Timestamps use the injected clock seam, not `chrono`.
- Pin promotion: `clap`, `serde`, `hmac`, `sha2` exact-pinned on first use.
- Clocks/crypto: cache key is 32 random bytes at 0600, created once; the HMAC name is RD-2's
  deliberate divergence.
- TDD placement/naming: functional (`assert_cmd`) for help/exit/bytes; unit for pipeline stages,
  exit map, cache name. `cache_key_hmac` is the required RD-2 test name.
- Security: no secret in `Debug`, help, logs or the cache; the cache holds only
  `{session_id,nonce,request_id,created}`.
- Copyright: standard header.

Shared defaults, restated verbatim (the plan's defaults; do not reference the plan instead):

- **Method and writer** — strict TDD, tests first; `tdd-rust-writer` per task, PR fixes by
  `pr-fix-rust-writer`.
- **Coverage** — 90% line and 90% branch for Rust (branch for Python/TypeScript, line for
  Kotlin/Swift, line+branch+method for C#); non-zero count; never excluded, lowered, or vacuous.
- **Oracle** — the pinned source tree (`python-sagemcom-api` v1.6.0 = `3759c4c…`,
  `saltrouter-cli` `2a1303c…`); port behaviour, not vibes; every row cites the pin, never `main`.
- **Fixtures** — captured from the pin, committed, compared with snapshots or exact asserts.
- **Toolchain** — edition 2024, `resolver = "3"`, `rust-version = "1.88"`, rustc 1.100.1;
  `nightly-2026-11-05` for coverage and Kani.
- **Panics** — `#![forbid(unsafe_code)]`; no `unwrap`/`expect`/`panic` in library code.
- **Dependencies** — library first, exact pins, promote on first use; rejected crates:
  `async-trait`, `chrono`, `ureq` (in the async app), `plist`, `sd-notify`, `tonic`/`prost`, any
  OpenSSL/system TLS.
- **Branch / PR / merge gate** — `topic/re6-cli-framework`, one PR per epic, squash-merge, delete
  the branch; required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

## Validation gate

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo nextest list -P unit --locked --message-format json > "${TMPDIR:-/tmp}/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/unit-list.json"
cargo nextest run -P unit --locked --no-fail-fast
cargo +nightly-2026-11-05 llvm-cov nextest -P unit --locked --branch \
  --ignore-filename-regex 'src/main\.rs$' --fail-under-lines 90
cargo +nightly-2026-11-05 llvm-cov report --branch --json \
  --output-path target/llvm-cov.json
jq -e '.data[0].totals.lines.percent >= 90 and .data[0].totals.branches.percent >= 90' \
  target/llvm-cov.json
cargo deny --locked --config deny.toml check
cargo audit --locked
cargo machete
cargo hack check --rust-version --workspace --all-targets --locked
./scripts/fixtures-verify.sh
```

Epic-specific:

```sh
! rg -n 'unwrap\(|expect\(' crates/sagemcom-cli/src
! rg -n 'chrono' crates/sagemcom-cli/src
cargo nextest run -P unit -E 'test(=cache_key_hmac)' --locked
```

All must exit 0; the `rg` checks must find no match; RD-2's named test must run and pass.

## Definition of done

- All 7 tasks done with acceptance demonstrated.
- Every §4.4 row is `match`/`fixed` with its named test here; `pretty`/`tsv`/`raw` stay `semantic` by
  the recorded exclusion. `login`/`logout` are `match`.
- RD-2 is `fixed` with `cache_key_hmac` green.
- Coverage ≥90/90 with a non-zero count; observed numbers in the PR body.
- `Gate success` green (only required context).
- No `BLOCKING:`/`todo!()`; every `OPEN:` closed with evidence.

## Finish

Hand back: branch + PR link; pinned toolchain; the stable seams (the command tree, the pipeline, the
exit map, the cache); parity evidence (row keys + test names + tiers + coverage + count); RD-2;
`OPEN:` decisions; or the exact `BLOCKING:` line and the last green commit SHA.
