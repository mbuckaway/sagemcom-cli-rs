# Epic task sheet — RE5 · Action primitive and public Rust API

| Field | Value |
|---|---|
| Epic | `RE5` |
| Phase(s) | `RE5.P1`, `RE5.P2` |
| Milestone | `M3` |
| Size | M (7 tasks) |
| Owner role(s) | `tdd-rust-writer` |
| Status | `pending` |
| Topic branch | `topic/re5-action-primitive-public-api` |
| Plan refs | `PROJECTPLAN.md` §2.1, §3 RE5, §4 RE5, §4.0 (`RFR-0`, `RFR-60`–`RFR-65`); `PARITY.md` §4.5; `DESIGN.md` §9, §14 |

## 1 Objective & outcome

A caller can issue any raw XMO action — `getValue`, `setValue`, `addChild`, `deleteChild`, arbitrary
RPC, batch — and use the library as a documented Rust API. Every builder's wire object preserves
declaration order, a batch returns positional outcomes, `parse_json` retries after trailing-comma
removal, `get_many` chunks at 90, and `rpc("reboot")` in the CLI layer forces `{"source":"GUI"}`.

Exact ownership: `crates/sagemcom-api/src/action.rs` (all builders, batch, unwrap, capability),
`lib.rs` (public surface, crate docs, doctest), crate `README.md`, and `Debug` redaction for
`ClientConfig`/`Session`.

Non-goals: no typed convenience method (RE3/RE4), no CLI command wiring (RE8), no daemon use (RE11),
no live reboot (the `rpc` shape is tested with a dry-run only).

## 2 Prerequisites & entry criteria

- `RE1.P1` Exit (envelope, errors) and `RE3.P1` Exit (value methods).
- The `Action`/`WireAction` types from RE0/RE1 are in place; this epic completes the primitive.
- Scope guards: the generic primitive never mutates caller parameters; only the CLI-layer reboot path
  overrides `{"source":"GUI"}`. No test sends an action to a live modem.

## 3 Task breakdown

### RT53 — Action builders [PORT]

- **Build:** `Action::{GetValue, SetValue, AddChild, DeleteChild, Rpc, Login, Logout}` and their wire
  serializers with declaration order preserved and optional fields omitted.
- **Dev-steps:**
  - Red: write a golden JSON test per builder.
  - Green: implement the serializers with `preserve_order`.
  - Refactor: one `optional` helper for omitted fields.
  - Validate: `logOut` has no xpath; `addChild` carries optional `uid`.
- **Acceptance:** a golden test compares each builder's JSON to the oracle shape; `logOut` has no
  xpath; `addChild` carries the optional `uid`; field order is insertion order
  (`sr_client.py:88-96,203`).
- **RFR-trace:** `RFR-60` — rows `action`, `set_action`, `add_action`, `delete_action` (§4.5).
- **Agent:** `tdd-rust-writer`.

### RT54 — Batch request and positional outcomes [PORT]

- **Build:** Send multiple actions in one envelope, assign ids at send in order, and return
  `ActionOutcome` per position with `ok`, `value`, `parameters`, `error`; a request-level error
  aborts the batch, an action-level error leaves the others.
- **Dev-steps:**
  - Red: write the three-action mixed test and the request-level abort test.
  - Green: implement batch send and outcome mapping.
  - Refactor: outcomes indexed by input position, never by callback order.
  - Validate: positions 0/1/2 asserted.
- **Acceptance:** a three-action mixed test asserts positions 0/1/2 and the request-level abort; the
  outcome order matches input order (`sr_client.py:245-283`).
- **RFR-trace:** `RFR-61` — row `request(actions)` (§4.5).
- **Agent:** `tdd-rust-writer`.

### RT55 — Value unwrapping, multi-node and capability [PORT]

- **Build:** Unwrap a single-key `{Leaf: value}`; return a list for a multi-node predicate; pass
  through `capability` when the reply carries it.
- **Dev-steps:**
  - Red: write one-value, many-values, multi-key and capability tests.
  - Green: implement the unwrap rules.
  - Refactor: one `unwrap_value` used by every value path.
  - Validate: a multi-key dict is unchanged.
- **Acceptance:** one value → scalar, many → list, multi-key dict unchanged; capability is visible on
  the outcome (`sr_client.py:285-294`; `DESIGN.md` §9).
- **RFR-trace:** `RFR-62` — rows `_parse_action`, `getValue multi-node`, `unwrap_value`,
  `getValue capability` (§4.5).
- **Agent:** `tdd-rust-writer`.

### RT56 — `parse_json` and `get_many` [PORT]

- **Build:** Strict JSON parse with one retry after removing trailing commas; `get_many` in chunks of
  90 with `raise_on_error=false` default and a per-key failure marker.
- **Dev-steps:**
  - Red: write the trailing-comma vector and the 91-key chunk test.
  - Green: implement both.
  - Refactor: one chunk-size constant.
  - Validate: a failed key is recorded, not fatal.
- **Acceptance:** a trailing-comma vector parses; a 91-key map makes two requests with sizes 90/1; a
  failed key is recorded, not fatal (`sr_client.py` parse/get_many rows; §4.5).
- **RFR-trace:** `RFR-63`, `RFR-65` — rows `parse_json`, `get_many` (§4.5).
- **Agent:** `tdd-rust-writer`.

### RT57 — `rpc` primitive and reboot parameter override [PORT]

- **Build:** One arbitrary action from `(xpath, method, parameters)`; in the CLI command layer (not
  the generic primitive) force `{"source":"GUI"}` for `reboot`.
- **Dev-steps:**
  - Red: write the generic-keeps-parameters test and the CLI-override dry-run test.
  - Green: implement the primitive; the override lives at the CLI boundary.
  - Refactor: the primitive never inspects the method.
  - Validate: a dry-run serializes without sending.
- **Acceptance:** a generic `rpc` keeps caller parameters; the CLI reboot path overrides them; a
  dry-run serializes without sending (`sr_client.py:328-331`). No live send in any test.
- **RFR-trace:** `RFR-64` — row `rpc` (§4.5).
- **Agent:** `tdd-rust-writer`.

### RT58 — Public surface, rustdoc and Debug redaction [PORT]

- **Build:** Curate `lib.rs` exports, document every public item, add the crate-level example against
  the fake modem as a doctest, and implement `Debug` redaction for `ClientConfig`/`Session`.
- **Dev-steps:**
  - Red: write the doctest and the redaction assertion first.
  - Green: curate exports and docs.
  - Refactor: no `pub` item without docs; no internal module leaked.
  - Validate: `cargo doc -- -D warnings` passes.
- **Acceptance:** `cargo doc -- -D warnings` passes; the doctest runs in the gate; `Debug` prints
  `<redacted>` for password/auth key/session; no public item is undocumented (`DESIGN.md` §14).
- **RFR-trace:** `RFR-0` — no parity row; public-surface enablement.
- **Agent:** `tdd-rust-writer`.

### RT59 — Raw-action contract suite [TEST]

- **Build:** Combine builders, batch results, unwrap, parse and RPC into one named suite, including
  the dry-run shape and a no-send assertion.
- **Dev-steps:**
  - Red: enumerate every §4.5 row as a failing test.
  - Green: wire the suite.
  - Refactor: one action golden per builder.
  - Validate: a reordered action object fails.
- **Acceptance:** every §4.5 row has a named test; the suite fails on a reordered action object; no
  live modem is used.
- **RFR-trace:** `RFR-60`, `RFR-61`, `RFR-62`, `RFR-63`, `RFR-64`, `RFR-65` — all §4.5 rows.
- **Agent:** `tdd-rust-writer`.

### Epic RFR-trace

| RFR | Tasks in this epic | Parity rows covered |
|---|---|---|
| `RFR-0` | RT58 | none (public surface) |
| `RFR-60` | RT53, RT59 | §4.5 `action`, `set_action`, `add_action`, `delete_action` |
| `RFR-61` | RT54, RT59 | §4.5 `request(actions)` |
| `RFR-62` | RT55, RT59 | §4.5 `_parse_action`, multi-node, `unwrap_value`, capability |
| `RFR-63` | RT56, RT59 | §4.5 `parse_json` |
| `RFR-64` | RT57, RT59 | §4.5 `rpc` |
| `RFR-65` | RT56, RT59 | §4.5 `get_many` |

## 4 TDD protocol

Unit tests own builders, unwrap, parse, chunking and the RPC override. The doctest is a test in the
gate. Goldens are exact JSON objects; field order is part of the assertion.

Negative matrix: `logOut` without xpath; `addChild` without `uid`; request-level abort; failed key in
`get_many`; trailing-comma retry; a multi-key dict unchanged; a reordered object fails; `Debug`
redaction.

Coverage: 90/90 line+branch, non-zero count, only `src/main\.rs$` excluded. The doctest counts as a
test but not toward the unit count.

## 5 CI updates

No new workflow or context. The `unit` profile grows; `rustdoc -D warnings` already covers the docs
job; the doctest is part of `cargo nextest`/`cargo test` per the nextest profile configuration. If
nextest does not run doctests in this workspace, add a `cargo test --doc` step to the existing `docs`
job and record it in `CI-AND-RELEASE.md` in the same PR; the required context stays `Gate success`.

## 6 Coding standards

Read `CODINGSTANDARDS-RUST.md`, `CODINGSTANDARDS-SIMPLECODE.md`, `CODINGSTANDARDS-SIMPLELANG.md`,
`CODINGSTANDARDS-COPYRIGHT.md`; the porting runbook for dict insertion order and `**extra`.

Repeat verbatim:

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
- **Branch / PR / merge gate** — `topic/re5-action-primitive-public-api`, one PR, squash-merge,
  delete; required context `Gate success`.
- **Deferral** — not allowed; `BLOCKING:` instead.
- **Change control** — a scope change updates the plan and the design decision list in the same PR.

Lint/`unsafe`: unchanged. Error types: the outcome type carries `ok`/`value`/`parameters`/`error`, not
a string. Async boundary: batch and `get_many` are async; the transport is the only I/O seam. Pin
promotion: `indexmap`/`serde_json` `preserve_order` as already pinned.

## 7 Validation required

```sh
gitleaks git --config .gitleaks.toml --redact --no-banner --log-opts="--all"
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo nextest list -P unit --locked --message-format json > "${TMPDIR:-/tmp}/unit-list.json"
jq -e '([."rust-suites"[].testcases | length] | add // 0) > 0' "${TMPDIR:-/tmp}/unit-list.json"
cargo nextest run -P unit --locked --no-fail-fast
cargo test --doc --workspace --locked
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
! rg -n 'unwrap\(|expect\(' crates/sagemcom-api/src
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --doc --workspace --locked
```

All must exit 0. The PR body lists every `pub` item and confirms a rustdoc paragraph for each.

## 8 Agents used

| Agent | Tasks |
|---|---|
| `tdd-rust-writer` | RT53–RT59 |

Sequential-writer rule: one writer inside `sagemcom-api`. RT53 → RT54 → RT55 → RT56 → RT57 serial;
RT58 (public surface) after RT53–RT57; RT59 last.

## 9 PR & merge

- Branch `topic/re5-action-primitive-public-api`; one PR; squash-merge; delete.
- PR body: each `RTnn` acceptance; the builder goldens; the §4.5 row table with test names; the
  doctest; the redaction proof; coverage and test count; every `OPEN:`.
- Green-check: `Gate success` only.
- A `fixed`/`match` row flips only with its green test here.

## 10 Deployment steps

No deployment. Artifacts land: builders and batch (`action.rs`), unwrap/parse/`get_many`, RPC, the
public surface and crate README/doctest, the contract suite. The API crate remains internal
(`publish = false`).

## 11 Exit criteria

`RE5.P1` Exit:

- [ ] Every §4.5 row has a named test.
- [ ] A dry-run test serializes actions and sends nothing.
- [ ] No typed method regresses.

`RE5.P2` Exit:

- [ ] `cargo doc -D warnings` builds.
- [ ] The crate README example compiles as a doctest against the fake modem.
- [ ] `lib.rs` exports exactly the documented public API; `Debug` redacts password and session.
- [ ] The API crate has no CLI/daemon dependency.

Status line: `2026-12-06 — RE5 pending; depends on RE1 and RE3.`

## 12 Open questions & risks

**Open questions**

- `OPEN: doctest execution in the gate — the workspace runs `cargo nextest`, which does not execute
  doctests by default; CI-AND-RELEASE.md does not list a `cargo test --doc` step — options: add
  `cargo test --doc` to the existing docs job, or a separate doctest job — evidence:
  CI-AND-RELEASE.md §4.3, DESIGN.md §15.1.` Fallback: add `cargo test --doc` to the `docs` job in the
  same PR and document it in `CI-AND-RELEASE.md`; the required context remains `Gate success`.
- `OPEN: crate README location — PROJECTPLAN §4 RT58 says "crate README"; DESIGN.md §1 does not list
  a README per crate — options: `crates/sagemcom-api/README.md` referenced from the docs, or the
  crate-level rustdoc only — evidence: RT58, DESIGN.md §14.` Fallback: `crates/sagemcom-api/README.md`
  plus the doctest; record the choice.

**Risks**

- `R-8` false green — mitigation: goldens assert exact objects and order; a reordered object fails.
- `R-11` redaction regression — mitigation: `Debug` assertions for password/auth key/session.
- `R-1` a live reboot from `rpc` — mitigation: the generic primitive never sends in tests; the CLI
  override is a dry-run test; RE4 owns the mocked reboot.
- `R-10` 61 untested CLI leaves drift — not this epic; the primitive's semantics are the shared base
  RE7/RE8 rely on.
