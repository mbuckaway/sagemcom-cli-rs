# Rust review — RE0 walking skeleton

Date: 2026-12-06 · Branch: `topic/re0-walking-skeleton` · Project: `cargo-workspace`, async
Reviewers: standards+ownership (Phase 1–2), security (3), performance (4a), simplification (4c),
test-quality (5). Read-only; fixes applied afterwards in the same branch.

## Totals

| Phase | blocker | major | minor | low |
|---|---:|---:|---:|---:|
| 1–2 standards / ownership / type safety | 0 | 2 | 13 | 7 |
| 3 error handling / security | 0 | 4 | 6 | 7 |
| 4a performance | 0 | 1 | 2 | 2 |
| 4c simplification | 0 | 3 | 4 | 0 |
| 5 test quality / coverage | 0 | 4 | 14 | 3 |
| **Deduped** | **0** | **11** | **28** | **15** |

Verified in the review pass: no `unsafe` token in first-party code; `#![forbid(unsafe_code)]` on all
three crates; no `unwrap`/`expect`/`panic!` in production; `cargo deny` clean; coverage 93.52% lines /
95.00% branches (40 branches, 2 missed) with `src/main.rs` excluded, 90.24% / 90.48% with it included.

## Fixed in this branch (severity in parentheses)

1. (major, security) `GlobalArgs`/`Cli` derive `Debug` over `password` → redacting `Debug`.
2. (major, security) `ConfigFlags` derives `Debug` over `password` → redacting `Debug`.
3. (major, perf) `with_insecure` clears the built client, rebuilding `reqwest::Client` per request →
   rebuild eagerly, one client per transport.
4. (major, correctness) PEM bundle kept only the first certificate → add every certificate.
5. (major, tests) `cli.rs` orchestration and the no-password arm untested → injectable client seam plus
   unit tests; functional no-password test.
6. (major, tests) paused-clock timeout assertion was vacuous → assert the request is held, not elapsed
   wall time.
7. (minor) `let _ = write_stderr` discards a result → handle the error; `BrokenPipe` exits 0.
8. (minor) `EnvelopeBody` `Debug` printed the auth key → redacting `Debug`.
9. (minor) `ClientConfig`/`ResolvedConfig` derived `Clone`/`PartialEq` over a secret → removed.
10. (minor) dead `HttpRequest.headers` capability → removed until a caller needs it.
11. (minor) `std::env::var_os` not covered by `disallowed-methods` → added with a reasoned `#[expect]`
    in the single config reader.
12. (minor) duplicate `serde_json` dev-dependency in the CLI manifest → removed.
13. (minor) release profile missing `opt-level`/`panic`/`overflow-checks` → added.

## Refuted / deliberately not changed

- **`render_error` extras (major, simplification)** — refuted: the extras map is the oracle's
  `{"error":{"type","message",...}}` contract (`output.py:141-142`) and RT16 tests it. Not dead.
- **`Config`/`ResolvedConfig`/`ClientConfig` layering (major, simplification)** — refuted: the split
  keeps the password out of the `Config` `Debug` and out of `cli.toml`; flattening would either store
  the secret in a `Debug`-able struct or duplicate resolution.
- **`[profile.default] default-filter = "none()"` (major, RS-16)** — kept by plan: a bare
  `cargo nextest run` must not silently run a subset; the CI gate asserts `-P unit` is non-empty
  before running, and the README/validation gate name a profile explicitly. Recorded as a deliberate
  deviation from the review's gate command, not a safety hole.
- **Loopback servers in `src/**/tests.rs` (minor, RS-20)** — kept: the loopback server is the test
  double for the transport unit under test; moving it to `tests/` would drop `transport.rs` out of the
  `-P unit` coverage lane.
- **Hand-written `RecordingTransport` / `SequenceNonceSource` instead of `mockall` (minor, RS-10)** —
  kept by plan: the traits are tiny, and the RT11 review dropped `mockall` to avoid the `async-trait`
  transitive.
- **Test names without the `test_` prefix (low, RS-9)** — partly fixed in later tasks; the remaining
  names are cited by `PARITY.md`, so renaming them would break the parity evidence. Recorded.
- **Response body size cap (minor, security)** — not added: the oracle has no cap and a cap is a
  behavioural divergence; recorded as an OPEN for the typed-models epic.
- **`--password` in argv (low)** — kept for oracle parity; help text points at env/`.env`.
- **`missing_safety_doc` omitted from the lint table (minor)** — deliberate: it is renamed/removed on
  rustc 1.100 and the crates are `forbid(unsafe_code)`.
- **No `src/lib.rs` in the CLI (minor)** — not added in RE0; the seam added for coverage keeps `main`
  thin enough. Recorded for the CLI-framework epic.

## Status

`Final Status: NEEDS ATTENTION` at review time; after the fixes above the gate was re-run (see the PR
body for the observed numbers).
