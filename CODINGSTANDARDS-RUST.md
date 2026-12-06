# Rust Coding Standards

## Core Philosophy

This standard governs first-party Rust code. It extends `CODINGSTANDARDS-SIMPLECODE.md` and does not repeat it. Apply both. Apply `CODINGSTANDARDS-SIMPLELANG.md` to every comment and message.

The compiler removes many defect classes. The rest need a lint, a test or a reviewer. Every rule below makes a failure visible to a tool or to a reviewer.

The maxim for this document: **Write Rust that returns errors instead of panicking. Keep `unsafe` out by default. Prove each branch with a test that can fail.**

**Key Principles:**

- **Safe by default.** The workspace denies `unsafe`, and a writer stops and asks before any `unsafe` block (see Unsafe Code and Undefined Behavior).
- **No panic in production.** The lint set denies `unwrap`, `expect`, `panic`, `todo` and slice indexing (see Error Handling and Panics).
- **Location is the category.** A test belongs to the category of the folder that holds it. Nextest profiles select the test binaries by kind and name [Trial T3].
- **TDD is mandatory.** Write the failing test first, then the code; a file gets its full test set before its code (RS-14).
- **Coverage floor.** Unit coverage is at least 90% line and 90% branch, each measured alone; a project may raise the floor (RS-13).
- **A skipped test is a defect.** `#[ignore]`, a `cfg` gate and `required-features` take a test out of the run while the run still passes [Trial T3].
- **Numbers measure execution, not behavior.** rustc gives `match` arms and `?` no branch entry, so a reviewer checks them by hand (RS-3) [Trial T1].
- **The loop runs single tests. The sweep runs the gates.** Never run a gate in the loop.
- **Every claim carries evidence.** Each command, flag, config key and version has a tag that says how it was checked.
- **Prefer a vetted crate.** Before writing a parser, client, config layer or abstraction, check the Canonical Crates table and install the vetted crate on first use. Hand-roll only when no admissible crate exists, and record the reason in a one-line code comment. `rules/prefer-library-code.md` overrides any SIMPLECODE objection to a first-use install.
- **Resolve the version at use time.** The Canonical Crates table names a crate and its feature guidance, never a version. Look up the current version on crates.io/docs.rs before adding it, and pin that resolved version in the project (`=x.y.z` in `[workspace.dependencies]` and a committed `Cargo.lock`). Never reuse a version number from this document or from memory.

## Scope & Applicability

**Applies to:** all new and modified first-party Rust source. Edition 2024 is the baseline for a Cargo crate (see Toolchain and Language Standard and Forbidden Constructs).

**Out of scope:** vendored third-party crates and generated code.

One standard serves five project kinds. RS-1 to RS-21 apply to every kind. Domain Blocks adds rules for each kind.

| Project kind | What the kind adds |
|---|---|
| Command-line tools and libraries | A test that spawns the built binary with `assert_cmd` is an integration test (see Test types). |
| Async services | RS-17 and RS-20 apply most here: RS-17 for async tests and RS-20 for HTTP clients. A loopback server test is an integration test [Unverified: not run (T18)]. |
| Embedded or `no_std` | RS-22. Host-first unit tests, and device tests as functional tests [Unverified: not run (T19), needs hardware]. |
| Android or other foreign function interface (FFI) code | RS-23 and RS-24. A seam test, a header drift check [Trial T23] and device runs [Unverified: not run (T20), needs the Android native development kit (NDK)]. |
| Desktop GUI (craft-libs + egui) | A `ui` test category for egui snapshots and exactly two real-window smokes; the craft-libs + egui + wgpu stack with no embedded webview (see Desktop GUI). |

A rule that needs hardware, the NDK or the Android Open Source Project (AOSP) tree says Unverified until a trial runs it.

### Legend

Each command, flag, config key and version carries a tag in square brackets.

| Tag | Meaning |
|---|---|
| `[Trial T<n>]` | The item ran in trial T<n> on 2026-11-05. `[Trial T3, T14]` names two trials. Trial T0 installed the tools and recorded their versions. Trial T23 re-ran the commands that three reviews corrected, and ran `cargo deny` and `cargo machete`, on small fixtures. |
| `[Docs]` | A primary document states it. Nothing ran. `[Docs: <source>]` names a source other than the tool pages. |
| `[Unverified: <reason>]` | No run. The reason names what is missing. |
| `[Policy]` | Rule text with no tool claim. |

The `T<n>` reports are kept outside this repository. The trials ran on 2026-11-05 in a Docker image that held stable Rust 1.99.1 and `nightly-2026-11-05`. This standard states every fact that it needs, so no reader opens a report.

Trials T9, T11, T12, T13 and T17 to T21 did not run. A claim that waits on one of them says Unverified. Trials T1, T3, T5, T6, T14, T15 and T16 ran their commands without `--locked`. Trials T2, T4, T7, T8, T10, T22 and T23 ran with it. The standard puts `--locked` on every cargo command that builds, checks, tests, documents or installs [Policy]. The command `cargo fmt` has no such option [Trial T23].

A production rule is an unnumbered bullet that starts with REQUIRED, PROHIBITED or PREFERRED. A bracket at the end of a production rule names the upstream rule behind it. The word `deviates` in the bracket marks a rule that differs from the upstream rule. The prefix `API` means the Rust API Guidelines. The prefix `ANSSI` means the ANSSI Secure Rust Guidelines. The prefix `MS` means the Microsoft Pragmatic Rust Guidelines. The prefix `RUSTSEC` names a RustSec advisory. `RFC 430` is the naming RFC.

A test or enforcement rule carries the ID `RS-n`, from RS-1 to RS-24. Rule IDs are stable. A removed rule keeps its number with a one-line Removed entry. A new rule takes the next free number [Policy].

## Toolchain

Versions in this file were checked on 2026-11-05 on host `x86_64-unknown-linux-gnu` (Debian 13). The toolchain floats on stable. A Rust release can then fail the gate with a new lint or move the coverage numbers. The tool table gives a date and a toolchain for each version. The crate table lists lockfile pins without dates.

| Tool | Version | Date | Verified on | Status |
|---|---|---|---|---|
| rustc | 1.99.1 (58cf8f9c3), LLVM 23.1.1 | 2026-10-13 | stable 1.99.1 | Trial T0, T7 |
| cargo | 1.99.1 (5f94df478) | 2026-08-27 | stable 1.99.1 | Trial T8 |
| clippy | 0.1.99 (58cf8f9c35) | 2026-10-13 | stable 1.99.1 | Trial T7 |
| rustfmt | 1.10.0-stable (58cf8f9c35) | 2026-10-13 | stable 1.99.1 | Trial T16 |
| Edition 2024 | stable since 1.85.0 | 2025-02-20 | stable 1.99.1 | Trial T7, T8 |
| Dated nightly | `nightly-2026-11-05`, rustc 1.101.0-nightly (2d20b42b8), LLVM 23.1.5 | 2026-11-04 | the nightly itself | Trial T0 |
| rustup | 1.29.3 (edbc831ce) | 2026-11-02 | host of the image | Trial T8 |
| cargo-nextest | 0.9.151 (6b3f99457), floor 0.9.150 | 2026-11-02 | stable 1.99.1 and the nightly | Trial T0, T3 |
| cargo-llvm-cov | 0.9.1 | 2026-09-06 | stable 1.99.1 and the nightly | Trial T1, T2 |
| cargo-hack | 0.6.46 | 2026-11-01 | stable 1.99.1 | Trial T8 |
| cargo-mutants | 27.1.0 | 2026-06-02 | stable 1.99.1 | Trial T15 |
| cargo-deny | 0.20.2 | 2026-07-09 | stable 1.99.1 | Trial T0, installed only |
| cargo-machete | 0.9.2 | 2026-04-15 | stable 1.99.1 | Trial T0, installed only |
| cargo-audit | 0.22.2 | 2026-06-05 | stable 1.99.1 | Trial T0, installed only |
| kani-verifier | 0.67.0 | — | macOS aarch64, Linux x86_64 | Docs only |
| cargo-vet | 0.10.3 | 2026-10-22 | stable 1.99.1 | Trial T0, installed only |
| cargo-semver-checks | 0.51.0 | 2026-10-03 | stable 1.99.1 | Trial T0, installed only |
| cbindgen | 0.29.4 | 2026-06-09 | stable 1.99.1 | Trial T0, installed only |
| bindgen-cli | 0.73.2 | 2026-09-08 | stable 1.99.1 | Trial T0, installed only |
| cargo-auditable | 0.7.7 | 2026-10-02 | not installed | Docs only |
| cargo-binutils | 0.4.0 | 2025-08-26 | not installed | Docs only |

The test rules also name these crates and one helper tool.

| Item | Version | Verified on | Evidence |
|---|---|---|---|
| jq | 1.7 | host | Trial T1 |
| mockall, mockall_double | =0.15.0, =0.3.1 | stable 1.99.1 | Trial T5 |
| tokio, tokio-test, tower-test | =1.54.1, =0.4.6, =0.4.0 | stable 1.99.1 | Trial T5 |
| rand, tempfile | =0.9.5, =3.27.0 | stable 1.99.1 | Trial T5 |
| proptest, insta | =1.12.0, =1.49.0 | stable 1.99.1 | Trial T15 |
| rstest, pretty_assertions | =0.28.0, =1.4.1 | stable 1.99.1 | Docs only |
| async-trait | 0.1.88, 0.1.89, 0.1.92 | stable 1.99.1 and the nightly | Trial T1 |

Dates of the Rust tools are build dates from `--version`. Dates of the cargo tools are crates.io release dates [Docs]. The sparse index carries no dates, so the standard does not recheck them. Rust 1.100.0 arrives on 2026-11-12. Trial T9 re-runs the coverage and install checks on it [Unverified: T9 not run]. An item that depends on 1.100.0 carries an Unverified tag until a run on it passes.

- **REQUIRED:** Commit `rust-toolchain.toml` at the workspace root with `channel = "stable"`, `profile = "minimal"` and `components = ["rustfmt", "clippy", "llvm-tools"]` [Trial T8]. A floating channel follows the latest release, and the minimal profile installs only what the gates use. Rustup lists the component `llvm-tools` as `llvm-tools-<host>` [Trial T8]. [ANSSI DENV-STABLE]
- **REQUIRED:** Install the toolchain with `rustup toolchain install` and no arguments, next to `rust-toolchain.toml` [Trial T8]. The bare install reads the file and installs the channel, the profile and all three components. Start each CI job with the check of sweep item 1.
- **REQUIRED:** Set `RUSTUP_AUTO_INSTALL=0` in CI and in the sweep environment [Trial T8]. A missing toolchain then fails with exit 1, and rustup does not download a second 823 MB toolchain. With the variable set, `rustup show active-toolchain` exits 1 on a missing toolchain, and the following `rustup toolchain install` exits 0 [Trial T8].
- **PROHIBITED:** Rely on a toolchain with a version name to satisfy `channel = "stable"` [Trial T8]. Rustup matches the name `stable-<host>` only, and a version-named toolchain triggers a second install. Bake each image under the name `stable` with `rustup toolchain install stable --profile minimal -c rustfmt -c clippy -c llvm-tools` [Trial T8].
- **REQUIRED:** Install the dated nightly with the command of sweep item 2 [Trial T0]. Choose a date that rustup serves with `llvm-tools` and `miri`, because a date without a component stops the lane.
- **REQUIRED:** Name the nightly date in one file that the gates read. Treat a bump of the nightly date or of the stable toolchain as its own group. The group has one commit, at the start of a phase. The sweep of that phase runs once before the push and finds a changed branch count or a broken export. Fix it in that run. Nightly output changes with each date.
- **PROHIBITED:** Use the nightly outside the named lanes, which are coverage, Miri and sanitizers. Run it as `cargo +nightly-<date> <command>` [Trial T1, T23]. All other commands run on stable, and only these lanes need unstable flags. [ANSSI DENV-STABLE, deviates for the named lanes]
- **PROHIBITED:** Set `RUSTC_BOOTSTRAP` or write `#![feature(...)]` in a stable crate [Docs]. The variable turns on nightly features in a stable build and drops the stability promise. Trial T1 ran `--branch` on stable with the variable and saw the same `async-trait` failures as on the nightly [Trial T1].
- **REQUIRED:** Set `rust-version` of an app, service or firmware crate to the lowest version that its dependencies need [Policy]. Raise it in its own commit when a dependency needs more. Cargo reports an unsupported toolchain as an error [Docs].
- **REQUIRED:** Set `rust-version` of a published library to a version that the library chooses, at 1.85 or higher [Trial T8]. Edition 2024 needs 1.85, and Cargo rejects 1.84 on every command with exit 101 [Trial T8].
- **REQUIRED:** Check `rust-version` with `cargo hack check --rust-version --workspace --all-targets --locked` [Trial T8, T23]. The check builds with the minimum supported Rust version (MSRV) toolchain and catches API use that `cargo check` on stable misses. It installs that toolchain on the first run with `rustup toolchain add`, because `cargo-hack` does it itself [Trial T8]. Treat that download as expected network use.
- **PROHIBITED:** Pass `--ignore-private` to `cargo hack` [Trial T8, T23]. The flag skips every private crate. A workspace of private crates then fails with exit 1, and a mixed workspace leaves its private crates unchecked.
- **REQUIRED:** Install each cargo tool with `cargo install --locked --version <v> <tool>` and list the exact versions in one file [Trial T0]. An exact version gives every run the same tool. Cargo 1.100 keeps `--locked` as a no-op [Unverified: Docs only, T9 not run].
- **REQUIRED:** Fix a new lint or a changed output from a new stable release in the run that finds it. Never defer it. A floating toolchain moves the gates without a decision.

## Canonical Crates

The table names the canonical crate and its feature guidance for each common need. It never pins a version. Resolve the current version on crates.io/docs.rs at use time and pin it in the project (Core Philosophy). Every crate fact below is read from crates.io, docs.rs, GitHub or RustSec, not run; a fact that a trial later runs gets a `[Trial]` tag.

- **REQUIRED:** Prefer the canonical crate over hand-rolled code. A non-canonical crate for a capability that this table names is a new decision; record it in the reviewed change that adds the dependency [Policy].
- **PROHIBITED:** A "ban" row is a ban on the crate as a **direct first-party dependency** only. Where the banned crate is a legitimate transitive, add a `deny.toml` `skip` entry with a reason; never a `deny` that redlines the gate on a transitive [Policy].
- **REQUIRED:** Confirm the resolved version's MSRV against the workspace `rust-version` at use time. Recent examples: sqlx 0.9 needs Rust ≥ 1.86, reqwest 0.13 needs ≥ 1.85 [Docs: crates.io, 2026-11-29].

| Domain | Canonical crate and feature guidance | Alternatives or discouraged |
|---|---|---|
| Async runtime | `tokio`, features `rt-multi-thread`, `macros`, `time`, `sync`, `io-util` (never `full`); add `net`, `process`, `signal`, `fs`, `io-std` per use | `async-std` (banned, RUSTSEC-2025-0052); `smol` (niche only) |
| HTTP client, async | `reqwest`, `default-features = false` + `rustls`, `http2`, `charset`, `system-proxy`, `json`, `gzip` (+`brotli`, `stream`) | — |
| HTTP client, sync | `ureq`, `default-features = false` + `rustls`, `gzip`, `json`, `cookies`, `charset`; reqwest `blocking` only if already on reqwest | — |
| HTTP low level | `hyper` | only for frameworks and tools, never application code |
| HTTP client, discouraged | — | `surf` (unmaintained), `isahc` (libcurl), `awc` (actix-only) |
| HTTP server | `axum` + `tower`/`tower-http` | `actix-web` only when raw throughput is the hard requirement |
| gRPC | `tonic` + `tonic-build`/`tonic-health`/`tonic-reflection` | — |
| OpenAPI | `utoipa` + `utoipa-axum`/`utoipa-swagger-ui` | `paperclip` (avoid) |
| Request validation | `garde` | `validator` (incumbent fallback) |
| Server end-to-end test | `axum-test`; `tower::ServiceExt::oneshot` for handler unit tests | `axum-test` is single-maintainer with fast major churn — keep the `oneshot` hedge |
| SQL, async default | `sqlx`, features `postgres`/`mysql`/`sqlite`; built-in pool + `sqlx migrate`; `query!` needs `DATABASE_URL` or offline `cargo sqlx prepare` | — |
| SQL, PostgreSQL low level | `tokio-postgres` + `deadpool-postgres` | only for LISTEN/NOTIFY/COPY/raw wire needs |
| SQL, SQLite sync | `rusqlite` (`bundled`); wrap in `spawn_blocking` in async | bundled = compiled C surface |
| SQL ORM | — | `sea-orm` (pinned to sqlx 0.8; breaks with the sqlx 0.9 line) / `diesel` (sync) only with a written reason |
| AWS SDK | `aws-config` + one `aws-sdk-<service>` per service, `behavior-version-latest` | **ban `rusoto`** (RUSTSEC-2022-0071) |
| AWS SES | `aws-sdk-sesv2` | `aws-sdk-ses` (legacy v1 only) |
| AWS Cognito | `aws-sdk-cognitoidentityprovider` | the C++/CLI-style `-idp` name does not exist |
| Error, library | `thiserror` | never expose `anyhow::Error` in a public API |
| Error, binary | `anyhow` | `snafu`/`eyre` (niche only) |
| Logging/observability | `tracing` + `tracing-subscriber` | `log` (facade only); `slog` (avoid) |
| Serialization | `serde` + `serde_json` | — |
| TOML | `toml` (toml-rs) for parse/serialize; `toml_edit` for lossless round-trip | — |
| YAML | `yaml_serde` | **ban `serde_yaml`** (archived); `serde-saphyr`/`oneyaml` are unsafe-free alternatives when YAML flows through `config`; `ron` niche |
| Config | `config` (default) | `figment` only with a written reason (profiles) — stale (~2024), and its `yaml` feature pulls the banned `serde_yaml` |
| CLI | `clap` (derive) | `bpaf` (combinators); `argh` (size-only) |
| Time/date | `jiff` (default) / `time` (alternative) | **ban `chrono` as a direct dep** (RUSTSEC-2026-0543, informational "unmaintained"; skip transitives) |
| uuid / rand / regex | `uuid` / `rand` / `regex` | — |
| once_cell | `std::sync::OnceLock`/`LazyLock` | drop `once_cell`/`lazy_static` (MSRV ≥ 1.80) |
| Secrets | `secrecy` + `zeroize` + `subtle` | constant-time compare; no `Debug`/`Clone`/`Serialize` on secrets |
| UI | `craft-libs` + `egui` + `eframe` + `wgpu`, one craft-libs `rev` | **no eframe `glow`/`egui_glow` renderer** (wgpu is the default; wgpu-hal's GLES backend uses the glow crate internally — the rule bans the renderer feature, not the transitive crate); **no embedded webview/browser** (see Desktop GUI) |

## Language Standard and Forbidden Constructs

- **REQUIRED:** Set `resolver = "3"` in the `[workspace]` table [Docs] and `edition = "2024"` in `[workspace.package]` [Docs]. Set `edition.workspace = true` in each member [Docs]. A virtual workspace has no package edition to infer the resolver from.
- **PROHIBITED:** Use an edition older than 2024 in a Cargo crate. A missing `edition` key means edition 2015 [Docs]. Soong modules follow the edition of their Soong branch [Unverified: needs the AOSP tree, T21]. Older editions lack the `unsafe` checks of edition 2024.
- **REQUIRED:** Write FFI items in the 2024 form `unsafe extern "C" { pub safe fn ...; }` and `#[unsafe(no_mangle)]` [Trial T7]. Edition 2024 rejects the old forms with a build error.
- **PROHIBITED:** Reference a `static mut`. Use `AtomicU64`, `Mutex`, `OnceLock` or `LazyLock` instead. Edition 2024 denies the reference through `static_mut_refs` [Docs].
- **REQUIRED:** Opt out of a lint with `#[expect(<lint>, reason = "...")]` and never with `#[allow]` [Trial T7]. An unfulfilled `expect` warns, and the warning fails under `CARGO_BUILD_WARNINGS=deny` [Trial T7]. A stale opt-out then shows up in the next run. [MS M-LINT-OVERRIDE-EXPECT]
- **REQUIRED:** Set `unstable_features = "forbid"` in `[workspace.lints.rust]` [Unverified: Docs only, T7 did not run it]. A stable crate then refuses `#![feature(...)]`.
- **PREFERRED:** Use let chains such as `if let Some(x) = a && x > 0` to flatten nested `if let` blocks. Let chains need edition 2024 and Rust 1.88.0 [Docs]. Flat code stays under the nesting limit.
- **PROHIBITED:** Place a module with `#[path]`. The Rust Style Guide avoids it. The module path then follows the file layout, so a reader finds each module by its name.

## Code Layout and Formatting

- **REQUIRED:** Commit `rustfmt.toml` at the workspace root with `edition = "2024"` and `style_edition = "2024"` [Trial T16]. Without it, a direct `rustfmt` run uses edition 2015 and fails on let chains with a parse error [Trial T16].
- **PROHIBITED:** Set an unstable rustfmt option such as `group_imports`, `imports_granularity` or `unstable_features` [Docs]. Unstable options need a nightly formatter.
- **REQUIRED:** Check the workspace with `cargo fmt --all -- --check` [Docs]. Read the exit code without a pipe, because a piped run once showed exit 0 beside a diff [Trial T16]. [ANSSI DENV-FORMAT]
- **REQUIRED:** Check one file with `rustfmt --check <leaf file>` [Trial T16]. Pass a file without `mod` children, because `rustfmt` also checks the children that a file declares [Trial T16].
- **REQUIRED:** Limit each function to 50 lines with `too-many-lines-threshold = 50` in `clippy.toml` [Trial T7]. A short function keeps one purpose. The lint counts lines of code between the braces and skips blank and comment-only lines [Trial T23]. A function that spans 52 lines passes. One that spans 53 lines fails [Trial T7]. SIMPLECODE Rule 10 states the limits of this section as review signals. This standard makes them gates.
- **REQUIRED:** Limit each function to 3 arguments with `too-many-arguments-threshold = 3` [Trial T7]. Bundle more values into a struct. The lint counts `self` as an argument. A method takes `self` and 2 more arguments, and a free function takes 3 [Trial T7]. This standard keeps that count, because it is the stricter reading [Policy].
- **REQUIRED:** Allow at most 3 nested blocks in a function, and set `excessive-nesting-threshold = 4` [Trial T7]. The lint passes three nested blocks, fails the fourth and ignores `match` arms without braces [Trial T7]. Use guard clauses, `?` and let chains to stay flat. This standard sets 4, because SIMPLECODE Rule 8 says about 4 levels [Policy]. The Clippy default is 0 [Docs].
- **REQUIRED:** Name `cognitive_complexity` at `warn` with `cognitive-complexity-threshold = 15` as a proxy [Trial T7]. The lint fires above 15 [Trial T7]. No Clippy lint measures cyclomatic complexity, so the limit of 10 stays a review item [Docs].
- **REQUIRED:** Keep `main.rs` thin. It parses arguments, builds the configuration, calls `run` in `lib.rs` and maps the error to an exit code. An integration test cannot call `main`, so the logic lives in `run`.
- **PREFERRED:** Order `Cargo.toml` keys as the Rust Style Guide says. Put `name` and `version` first in `[package]` and `description` last. Version-sort the keys of every other section [Docs]. A fixed order keeps diffs small.

## Naming

- **REQUIRED:** Write crates, modules, functions, methods and locals in `snake_case`. Write types, traits and variants in `UpperCamelCase`. Write constants and statics in `SCREAMING_SNAKE_CASE`. One casing per kind lets a reader tell the kind from the name. [API C-CASE, RFC 430]
- **REQUIRED:** Treat an acronym as one word, so write `Uuid` and `uuid` and never `UUID`. Allow a single-letter word only at the end of a name. A fixed rule avoids names that differ only in case. [API C-CASE, RFC 430]
- **PROHIBITED:** Use a `get_` prefix on a getter. Name the getter after the field. Use `as_`, `to_` and `into_` for conversions according to their cost, and `iter`, `iter_mut` and `into_iter` for iterators. [API C-GETTER, C-CONV, C-ITER]
- **PREFERRED:** Name a fallible constructor `try_new`. The name tells the caller that the call can fail. [Policy]
- **REQUIRED:** Name a feature without a `use-` or `with-` prefix. Order the words of an error type as verb, object, `Error`, such as `ParseAddrError`. The name then states the capability or the failure in one fixed order. [API C-FEATURE, C-WORD-ORDER]

## Ownership, Borrowing and Lifetimes

- **REQUIRED:** Borrow before you clone. Try to fix the ownership first. Write a comment that gives the reason beside each `.clone()` that only satisfies the borrow checker. A clone that silences the compiler hides the real ownership problem.
- **REQUIRED:** Take `&str`, `&[T]` or `impl AsRef<Path>` in a parameter, not `String`, `Vec<T>` or `PathBuf`, unless the function stores the value. A borrowed parameter lets the caller decide whether to copy. [API C-CALLER-CONTROL, C-GENERIC, MS M-IMPL-ASREF]
- **PROHIBITED:** Add `Rc<RefCell<_>>` or `unsafe` to silence the borrow checker. Restructure the ownership first. Both turn a compile-time error into a run-time or soundness failure.
- **PREFERRED:** Use the shared pointer that matches the thread model. Take `Arc` across threads, `Rc` in single-threaded code and one owner where that suffices. Keep smart pointers out of public signatures, because they force a design on the caller. [MS M-AVOID-WRAPPERS]
- **PREFERRED:** Elide lifetimes. Name a lifetime only when two references need a relation that the compiler cannot infer. A named lifetime adds words without adding a check.
- **PROHIBITED:** Call `mem::forget` or `Box::leak`. Deny the lint `mem_forget` [Trial T7]. No lint covers `Box::leak`, so a reviewer greps for it [Policy]. Both skip the destructor and leak the resource. [ANSSI MEM-FORGET, MEM-FORGET-LINT, MEM-LEAK]
- **REQUIRED:** Write a `Drop` implementation that never panics and never blocks. Offer a `close` method that returns `Result` for cleanup that can fail. A destructor cannot report an error to its caller. [API C-DTOR-FAIL, C-DTOR-BLOCK]

## Unsafe Code and Undefined Behavior

- **REQUIRED:** Stop and ask before you write any `unsafe` code (RS-7). Report why the task seems to need it. Models still add `unsafe` when the instruction asks for safe Rust. [ANSSI LANG-UNSAFE]
- **REQUIRED:** Set `unsafe_code = "deny"` in `[workspace.lints.rust]` [Trial T7] and put `#![forbid(unsafe_code)]` at the root of each logic crate [Trial T7]. A logic crate holds no FFI, firmware or `main` code. The attribute beside the Cargo-set `deny` raises no conflict [Trial T7]. [ANSSI LANG-UNSAFE]
- **PROHIBITED:** Set `unsafe_code = "forbid"` in the workspace, or mix `forbid` with `#[expect(unsafe_code, reason = "...")]` in one crate [Trial T7]. Both fail with E0453 [Trial T7].
- **REQUIRED:** Confine `unsafe` in an FFI or firmware crate to one module marked `#[expect(unsafe_code, reason = "...")]` [Trial T7]. The `expect` covers `unsafe extern`, `unsafe fn`, `unsafe {}` and `#[unsafe(no_mangle)]` in that module only, so an `unsafe` block elsewhere still fails [Trial T7]. [MS M-UNSAFE]
- **REQUIRED:** Use `unsafe` only for FFI and platform calls, for a novel abstraction, or for performance that a benchmark justifies. Each other use has a safe alternative. [MS M-UNSAFE, ANSSI LANG-UNSAFE]
- **REQUIRED:** Put a `// SAFETY:` comment directly above each `unsafe` block and keep one unsafe operation in it. Name the precondition, the guarantee that makes it hold, and the consequence if it did not. Deny `undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block` [Trial T7]. A `// SAFETY: should be fine` passes the lint and proves nothing; a reviewer rejects it. Each operation then has its own justification.
- **REQUIRED:** Set `unsafe_op_in_unsafe_fn = "deny"` [Trial T7] and wrap each unsafe operation of an `unsafe fn` in an `unsafe {}` block. Edition 2024 only warns by default [Docs].
- **REQUIRED:** Write a `# Safety` section on each `unsafe fn` and each `unsafe trait`. The caller must know the conditions that avoid undefined behavior. The lint `missing_safety_doc` checks public items [Docs]. [API C-FAILURE]
- **REQUIRED:** Declare an `unsafe fn` or `unsafe trait` only when misuse risks undefined behavior, and never expose an unsound safe API. An unsound abstraction breaks every caller. [MS M-UNSAFE-IMPLIES-UB, M-UNSOUND]
- **REQUIRED:** Wrap unsafe code in a safe API. Where that is impossible, mark the API `unsafe` and document each usage condition. [ANSSI LANG-UNSAFE-ENCP]
- **PROHIBITED:** Call `mem::uninitialized`. Justify each `MaybeUninit` use in a `// SAFETY:` comment. Reading uninitialized memory is undefined behavior. [ANSSI MEM-UNINIT]
- **REQUIRED:** Justify each `mem::transmute`, `transmute_copy` and `MaybeUninit::assume_init` in a `// SAFETY:` comment naming the layout or initialization invariant, and cover it with a Miri unit test. These operations are undefined behavior on the smallest mistake. [Policy]
- **REQUIRED:** Run Miri on each crate that contains `unsafe` (RS-7, sweep item 9) with `MIRIFLAGS="-Zmiri-strict-provenance -Zmiri-symbolic-alignment-check"`. Every `unsafe` block must have a unit test path that Miri executes; an `unsafe` block reached only through an integration or FFI test is a finding. Miri cannot call foreign functions and does not catch every violation [Docs]. It detects undefined behavior that tests miss. [MS M-UNSAFE]
- **PREFERRED:** Run AddressSanitizer and then ThreadSanitizer in separate runs on the dated nightly for crates with FFI or threads [Unverified: not run, T13]. A sanitizer build may need `-Zbuild-std` and `--target` [Docs].

## Types, Integers and Arithmetic

- **REQUIRED:** Use `checked_*`, `wrapping_*` or `saturating_*` for arithmetic that can overflow on external input. The plain operators panic in debug builds and wrap in a default release build. [ANSSI LANG-ARITH]
- **PREFERRED:** Enable `arithmetic_side_effects` in a crate that computes sizes from untrusted input [Docs]. Set it with `#![warn(clippy::arithmetic_side_effects)]` at the crate root, because a member cannot add a local lint key [Trial T7]. The lint flags every arithmetic operation, so never enable it for the workspace.
- **PROHIBITED:** Use `as` for a numeric conversion that can lose information. Use `From` or `TryFrom`. The pedantic lints `cast_possible_truncation`, `cast_sign_loss`, `cast_precision_loss` and `cast_lossless` warn, and the gate denies warnings [Trial T7].
- **REQUIRED:** Guard `/` and `%` against a zero divisor and against `MIN / -1` when the divisor comes from outside. Use `checked_div` and `checked_rem`. Both cases panic in every build mode. [ANSSI LANG-ARITH]
- **REQUIRED:** Never override `debug-assertions` or `overflow-checks` in a development profile [Docs]. The default checks catch overflow before release. [ANSSI DENV-CARGO-OPTS]
- **PREFERRED:** Set `overflow-checks = true` in the release profile of a service or firmware crate [Unverified: cost not measured]. Soong builds use overflow checks [Unverified: AOSP tree not read], so a wrap becomes a visible failure.
- **PREFERRED:** Use `str` and `String` for text and `OsStr`, `Path` and `PathBuf` for operating-system paths. Use `CStr` and `CString` at an FFI boundary and `[u8]` and `Vec<u8>` for bytes. Each type states what the data means.

## Error Handling and Panics

- **REQUIRED:** Return `Result` for a failure that the caller can act on. Return `Option` only for plain absence. `Result` is the default for a function that can fail.
- **REQUIRED:** Deny `unwrap_used` and `expect_used` in production code [Trial T7]. Unwrapping an error is a conscious decision of the caller. [ANSSI LANG-LIMIT-PANIC-SRC]
- **REQUIRED:** Write a proven invariant as `#[expect(clippy::expect_used, reason = "...")]` [Trial T7]. Add a `# Panics` section, because the `expect` still triggers `missing_panics_doc` [Trial T7]. [API C-FAILURE]
- **REQUIRED:** Deny `panic`, `todo` and `unimplemented` in production code [Trial T7]. Panic only to report a broken contract, with a clear message. A detected bug is not a recoverable error. [ANSSI LANG-LIMIT-PANIC, MS M-PANIC-ON-BUG]
- **PROHIBITED:** Index or slice with `[]` unless the bound is proven. Use `get`. Deny `indexing_slicing`, which flags every index [Trial T7]. Opt out for a proven index with `#[expect(clippy::indexing_slicing, reason = "...")]` [Docs]. An out-of-range index panics. [ANSSI LANG-ARRINDEXING]
- **REQUIRED:** Define a library error type with `thiserror` 2.x [Docs]. Let an application use `anyhow` [Docs]. Implement `From<Other>` for an owned wrapped error and use `?`. A library owns its error type, and an application only reports errors. [MS M-APP-ERROR, M-FROM-ERROR]
- **REQUIRED:** Make each error type implement `Error`, `Send`, `Sync`, `'static`, `Display` and `Debug`. Write `Display` text in lowercase, short and without final punctuation. Never use `()` or a bare `String` as an error type. Expose a wrapped cause through `source()` or through `Display`, never both. A chain that shows both prints the cause twice. [API C-GOOD-ERR, ANSSI LANG-ERRWRAP]
- **REQUIRED:** Add context at each layer boundary of application code with `anyhow::Context` [Docs]. Keep error types small, because `result_large_err` warns on a large `Err` variant [Docs]. Context tells the reader where the failure happened.
- **REQUIRED:** Never discard a `Result`. The lint `unused_must_use` warns by default [Docs], and the gate denies warnings [Trial T7]. Put `#[must_use]` on builders and on types whose drop loses work. A reviewer greps for `let _ =` on a `Result`, because it bypasses the lint [Policy]. An ignored error hides a failure.
- **REQUIRED:** Document `# Errors` on each public function that returns `Result` and `# Panics` on each function that can panic. The pedantic lints `missing_errors_doc` and `missing_panics_doc` check this [Trial T7]. [API C-FAILURE]
- **PROHIBITED:** Call `catch_unwind` outside the single boundary helper of an unwind `cdylib` [Trial T10]. The helper returns an error code and does nothing under `panic = "abort"` [Trial T10]. A panic that crosses an FFI boundary is a defect. [ANSSI FFI-NOPANIC, MS M-PANIC-IS-STOP]
- **REQUIRED:** State the panic strategy of each crate kind in its README. A service uses `unwind` and treats a task panic as a `JoinError` [Trial T10]. An AOSP or embedded crate uses `abort` and has no `catch_unwind` [Trial T10]. Package overrides cannot set `panic` [Docs].
- **PROHIBITED:** Set `[profile.test] panic` [Trial T10]. Cargo ignores the key and warns. `cargo test` and nextest ignore the `panic` key of other profiles too. Only a run of the built binary shows an abort with exit 134 [Trial T10].
- **REQUIRED:** Name the application binary interface (ABI) on every `extern` item. Use `extern "C-unwind"` only when the caller expects unwinding [Trial T10]. A plain `extern "C"` function aborts on an escaping panic even under `unwind` [Trial T10]. It has done so since Rust 1.81 [Docs], and the trial saw exit 134 [Trial T10].
- **REQUIRED:** Validate every value at the trust boundary before use — HTTP body, headers and query; gRPC messages and metadata; CLI arguments; environment; files; FFI pointers. Reject unknown `serde` fields with `deny_unknown_fields`, cap lengths, depth and allocations, and reject `..` in paths. A typed validating constructor (API Design) is the preferred home for the check. [Policy]

## API Design

- **REQUIRED:** Keep items private by default. Use `pub(crate)` for crate-internal items and keep struct fields private unless the type is plain data. Warn on `unreachable_pub` [Trial T7]. A private item changes without a major release. [API C-STRUCT-PRIVATE]
- **REQUIRED:** Derive `Debug` on each public type, and derive the other common traits where they are sound. Warn on `missing_debug_implementations` [Trial T7]. Users expect the common traits. [API C-COMMON-TRAITS, C-DEBUG]
- **REQUIRED:** In a published library, mark each public enum, error type and struct with public fields `#[non_exhaustive]` in its first release. Adding the attribute later is a major change [Docs]. The attribute has no effect inside the defining crate. It lets a later release add variants or fields without a major change. Give a `#[non_exhaustive]` struct a constructor, or keep its fields private. Code outside the crate cannot build it with a struct literal [Docs].
- **REQUIRED:** Wrap a value in a newtype when it has an invariant or when two values of one primitive type can be confused. Give the newtype a validating constructor. Replace a `bool` or `Option` argument with an enum. A deliberate type carries the meaning and the invariant. [API C-NEWTYPE, C-CUSTOM-TYPE, C-VALIDATE, MS M-STRONG-TYPES-GUARD]
- **PREFERRED:** Add a builder to a type with four or more optional inputs, and validate in `build()`. A long list of optional arguments is hard to read. [MS M-INIT-BUILDER, API C-BUILDER]
- **REQUIRED:** Implement `From` or `TryFrom`, and never `Into` or `TryInto` directly. The blanket implementation then gives the reverse conversion. [API C-CONV-TRAITS]
- **PREFERRED:** Take `impl Read` or `impl Write` for I/O in a library function. Do not enable the Clippy lint `impl_trait_in_params`, because it blocks explicit generics at the call site [Docs]. The caller then chooses the source or the sink. [MS M-IMPL-IO]
- **PROHIBITED:** Expose a third-party type in a public signature unless that dependency is part of the API contract. A dependency upgrade then breaks your users. [MS M-DONT-LEAK-TYPES, API C-STABLE]
- **REQUIRED:** Run `cargo semver-checks` on each published library before a release [Unverified: not run, T12]. The tool does not catch every break [Docs]. It finds many API breaks before users do.
- **PREFERRED:** Seal a trait that downstream crates must not implement. Adding a method to a sealed trait is not a breaking change. [API C-SEALED]
- **REQUIRED:** Give each item one public path and use no glob re-exports. Duplicate paths appear during refactors and confuse users. [MS M-SINGLE-ITEM-PATH]
- **REQUIRED:** Document each public item and add `#![warn(missing_docs)]` at the root of each published library [Docs]. A member cannot add a local lint key, so the attribute carries the opt-in [Trial T7]. Write the first sentence as one line of about 15 words. [API C-CRATE-DOC, MS M-FIRST-DOC-SENTENCE]
- **REQUIRED:** Write the first sentence of each doc comment in the imperative, such as "Return the label." SIMPLELANG Rule 9 sets this voice for every language, so it wins over the third-person habit of Rust documentation [Policy].

## Concurrency and Async

- **REQUIRED:** In a crate that links `std`, use Tokio as the only async runtime. Do not add `async-std`, because the crate is discontinued. Firmware follows Embedded and `no_std` Firmware. [RUSTSEC-2025-0052]
- **PROHIBITED:** Call blocking code in an async function. Use `spawn_blocking` for bounded blocking work, and rayon or a dedicated thread for CPU-bound work. Code that runs long without an `.await` stops other tasks. [MS M-YIELD-POINTS]
- **REQUIRED:** Set `timeout`, `connect_timeout` and `read_timeout` on each `reqwest` client [Docs]. Wrap any other network call in `tokio::time::timeout` [Docs]. The default is no timeout.
- **REQUIRED:** Retry a transient failure with `backon`, using exponential backoff, jitter and a fixed attempt cap. Do not use `backoff`. The `backoff` crate is unmaintained. [RUSTSEC-2025-0012]
- **REQUIRED:** State the cancellation safety beside each `select!` branch, and use cancel-safe calls such as `mpsc::Receiver::recv` in a loop [Docs]. A dropped branch must lose no data.
- **REQUIRED:** Use `std::sync::Mutex` in async code unless the guard must cross an `.await`. Never hold a std guard across an `.await`. The lint `await_holding_lock` catches the second case [Docs]. The Tokio documentation calls the std mutex often preferred in async code.
- **REQUIRED:** Shut down with one `CancellationToken`, tasks tracked by `TaskTracker` or `JoinSet`, a signal and a bounded wait [Docs]. The signal is `ctrl_c` or SIGTERM. Each part must learn that the program stops, and the program must wait for it.
- **REQUIRED:** Make each spawned future `Send + 'static`, and bound each channel. In async code use `tokio::sync::mpsc::channel(n)`. Between threads use `std::sync::mpsc::sync_channel(n)`, because `std::sync::mpsc::channel` has an infinite buffer [Docs]. A bounded channel gives back-pressure.
- **REQUIRED:** Make each public type `Send`, unless it holds a non-`Send` handle on purpose. Give a service type `Clone` with an `Arc` inside. A type that is not `Send` cannot cross a task boundary. [API C-SEND-SYNC, MS M-TYPES-SEND, M-SERVICES-CLONE]
- **PREFERRED:** Use native `async fn` in traits for static dispatch [Trial T1]. A `pub` trait without a `Send` bound triggers `async_fn_in_trait` [Trial T5], so write `#[expect(async_fn_in_trait, reason = "...")]` [Trial T23] or declare `-> impl Future<Output = ..> + Send` [Trial T5]. Static dispatch needs no macro.
- **PROHIBITED:** Use the `async-trait` crate in a crate under the coverage gate (RS-13) [Trial T1]. See The `async-trait` ban in Coverage.
- **PREFERRED:** Use message passing and `std::thread::scope`. Message passing avoids shared locks [Policy].
- **REQUIRED:** Document the lock order beside each pair of locks. Rust prevents data races but not deadlocks [Docs]. Locking twice in one thread may panic or deadlock [Docs].
- **REQUIRED:** Treat a poisoned lock as a bug. Call `expect` under `#[expect(clippy::expect_used, reason = "a poisoned lock is a bug")]` [Trial T7] and never call `into_inner` without a reason [Docs]. A panic that held the lock may have left the data inconsistent.
- **REQUIRED:** Use `SeqCst` for atomics. A weaker ordering carries a comment that names the happens-before edge. `SeqCst` adds a single global order, and `Relaxed` gives no ordering [Docs].
- **PROHIBITED:** Call `std::env::set_var` or `std::env::remove_var` after the program starts a thread [Docs]. Edition 2024 marks both `unsafe`. Read the environment once in `main` before any thread starts. The calls are unsound in a multithreaded program on some platforms. [RUSTSEC-2020-0159, RUSTSEC-2020-0071]

## Observability, Configuration and Secrets

- **REQUIRED:** Let a library log through `tracing` or `log` only, and never call `set_global_default` there [Docs]. The binary installs the one subscriber in `main` with `try_init`, because `init` panics when a subscriber already exists [Docs]. A library that installs a subscriber takes the choice from the application.
- **PROHIBITED:** Write `println!`, `eprintln!` or `dbg!` in a library or a service. Deny `print_stdout`, `print_stderr` and `dbg_macro` [Trial T7]. A command-line tool writes through a `Write` value that `main` passes to `run`. Production code uses telemetry, not printing. [MS M-LOG-NOT-PRINT]
- **REQUIRED:** Log with named fields, not formatted strings, and keep hot inner loops free of logging. A field is searchable and a formatted string is not. [MS M-LOG-STRUCTURED, M-LOG-OVERHEAD]
- **REQUIRED:** Put `#[instrument(skip_all, fields(...))]` on each function that takes a secret or a request body [Docs]. The attribute records all arguments through `Debug` by default.
- **PROHIBITED:** Enable the max-level features of `tracing` or `log` in a library [Docs]. These features are global, so a library would set the level for the whole program.
- **PROHIBITED:** Hard-code a configuration value such as a domain name, host, port, path, credential or limit. Read it once at startup into one typed settings struct from the environment. Give each fixed protocol or format value a named `const` and a comment. [MS M-DOCUMENTED-MAGIC]
- **REQUIRED:** List `std::env::var` in `disallowed-methods` of `clippy.toml` with a `reason` [Trial T23]. Only the configuration module reads the environment, and it opts out with `#[expect(clippy::disallowed_methods, reason = "...")]` [Trial T23]. The lint warns by default, so the gate fails on a stray call [Trial T23]. One reader keeps the settings in one place.
- **REQUIRED:** Hold a secret in `secrecy::SecretString` or `SecretBox` and never log it [Docs]. The type wipes the value on drop through `zeroize`. It cannot remove copies that a move or a reallocation made earlier [Docs]. A secret type keeps its value out of `Debug` output [Unverified: secrecy code not read].
- **REQUIRED:** Use `tracing-subscriber` as the canonical subscriber: `fmt` (human-readable) locally and `json` in production, with an `EnvFilter` from the default environment (`RUST_LOG`). Compose layers over a `Registry` when more than one output is needed [Docs]. Distributed tracing and metrics export are a deferred follow-up, not a default.
- **PROHIBITED:** Derive `Debug`, `Display` or `Clone` on a type that holds a secret, and never serialize one. Compare secrets with `subtle::ConstantTimeEq`, never `==`. Keep a secret out of error messages and `anyhow`/`thiserror` contexts. [Policy]

## Security and Supply Chain

- **REQUIRED:** Add a dependency only in a reviewed change that records its name, version, Software Package Data Exchange (SPDX) licence and source. Record why `std` or an existing dependency does not do the job. Record whether the crate has a `build.rs`, a proc macro or `unsafe`. The reviewer then sees the cost of the crate. [ANSSI LIBS-VETTING-DIRECT, LIBS-VETTING-TRANSITIVE]
- **REQUIRED:** Confirm each new crate on docs.rs and never name a crate from memory. A crate counts as new unless the `Cargo.toml` of the crate lists it in `[dependencies]` or `[dev-dependencies]`. Generated code invents crate names, and a typosquat steals keys at run time.
- **REQUIRED:** Commit `Cargo.lock` for every workspace and pass `--locked` to each cargo command that builds, checks, tests, documents or installs [Trial T7]. The command `cargo fmt` has no such option [Trial T23]. A locked build uses the versions that a reviewer saw. [ANSSI DENV-CARGO-LOCK]
- **REQUIRED:** Run `cargo deny --locked --config deny.toml check` with an explicit `deny.toml` [Trial T23]. The exit code is a bitset: 1 advisories, 2 bans, 4 licenses and 8 sources [Docs]. A run that rejected a licence exited 4 [Trial T23]. Write every key, because the cargo-deny pages disagree on some defaults [Docs]. [ANSSI LIBS-AUDIT]
- **REQUIRED:** Run `cargo audit --locked` [Unverified: not run, T11]. cargo-deny and cargo-audit read the same RustSec database, but `cargo audit` adds yanked-version checks against the live registry and `cargo audit bin` on auditable release artifacts. Keep the two exit codes separate.
- **REQUIRED:** Commit `supply-chain/config.toml`, `audits.toml` and `imports.lock`, and run `cargo vet check --locked` in the gate. Require `cargo vet certify` (with reviewer sign-off) for any new crate that has `unsafe`, a `build.rs` or a proc macro. cargo-deny covers known advisories; cargo-vet covers who read the code. [Policy]
- **REQUIRED:** Start `deny.toml` from the values below. All four tables loaded and passed in Trial T23, including `unsound = "all"` [Trial T23].

```toml
[sources]           # [Trial T23]
unknown-registry = "deny"
unknown-git = "deny"
allow-git = []
# a crates.io dependency passed with no allow-registry key [Trial T23]

[bans]              # [Trial T23]
wildcards = "deny"
multiple-versions = "deny"   # each skip entry carries a reason
deny = []                    # seed each direct dep banned in Canonical Crates, with a reason
skip = []                    # each legitimate transitive (e.g. chrono via rusqlite, glow via wgpu-hal) with a reason

[advisories]        # [Trial T23]
unmaintained = "all"
unsound = "all"
yanked = "deny"
ignore = []                  # only a RUSTSEC ID with a reason

[licenses]          # [Trial T23]
allow = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "CC0-1.0", "MPL-2.0"]   # [Policy]
```

- **REQUIRED:** Allow only the licences of the default list above [Policy]. A crate that needs another licence is a new decision. Record it in the merge request that adds the crate, and add the licence to the list in that merge request. Each `exceptions` or `clarify` entry carries a reason.
- Cargo-deny reads each `allow` entry as an SPDX identifier. It accepted all nine names, and `Foo-1.0` failed with `unknown term` and exit 1 [Trial T23]. A run without `Unicode-3.0` rejected `unicode-ident` and exited 4 [Trial T23]. An entry that no crate uses only warns [Trial T23].
- **REQUIRED:** Run `cargo machete` and never `cargo machete --with-metadata` [Trial T23]. A run on an unused dependency exited 1, and a run with the dependency used exited 0 [Trial T23]. The flag may modify `Cargo.lock` [Docs]. An unused dependency adds attack surface and build time.
- **REQUIRED:** Set `publish = false` in `[workspace.package]` for each internal crate until a registry is named [Trial T8]. Set `publish.workspace = true` in each internal member, because the workspace key has no effect until a member opts in [Docs]. A published library sets `publish` itself. A private crate cannot reach crates.io by mistake.
- **PROHIBITED:** Store a registry token in the repository or in a plain-text `credentials` file. Set `global-credential-providers` in the `[registry]` table to an operating-system provider such as `cargo:libsecret`, `cargo:macos-keychain` or `cargo:wincred` [Docs]. The `cargo:token` provider stores the token in plain text [Docs].
- **PROHIBITED:** Run `cargo fix`, `cargo clippy --fix` or `cargo audit fix` in a gate without a human review of each automatic change [Docs]. `cargo audit fix` is experimental [Docs]. [ANSSI DENV-AUTOFIX]
- **PREFERRED:** Build a release binary with `cargo auditable build --release` [Unverified: no run]. The tool embeds the dependency tree, so `cargo audit bin` can read it from the binary [Docs].

## Build System and Tooling

- **REQUIRED:** Declare lints once in `[workspace.lints]` of the root manifest and set `[lints] workspace = true` in each member [Trial T7]. A member that adds a local lint key fails for the whole workspace with exit 101 [Trial T7]. Opt out in source with `#[expect(..., reason = "...")]`.
- **REQUIRED:** Use this lint block. It holds the lints that decisions in this standard name. The first two clippy keys set the groups.

```toml
[workspace.lints.clippy]            # [Trial T7]
all = { level = "warn", priority = -1 }
pedantic = { level = "warn", priority = -1 }
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"
todo = "deny"
unimplemented = "deny"
dbg_macro = "deny"
print_stdout = "deny"
print_stderr = "deny"
indexing_slicing = "deny"
undocumented_unsafe_blocks = "deny"
multiple_unsafe_ops_per_block = "deny"
mem_forget = "deny"
allow_attributes_without_reason = "deny"
cognitive_complexity = "warn"

[workspace.lints.rust]              # [Trial T7]
unstable_features = "forbid"
unsafe_code = "deny"
unsafe_op_in_unsafe_fn = "deny"
missing_safety_doc = "deny"
unreachable_pub = "warn"
missing_debug_implementations = "warn"
```

- **REQUIRED:** Give each lint group `priority = -1` and write lint names with underscores [Trial T7]. A group at priority 0 gives `lint_groups_priority` warnings [Trial T7]. A hyphenated key such as `unwrap-used` warns on every command, and the gate does not catch it [Trial T7]. A reviewer searches each `Cargo.toml` for a hyphen inside a lint key [Policy].
- **PROHIBITED:** Enable the whole `restriction` or `nursery` group. Name each lint. Clippy warns that the whole group is not recommended and its lints contradict each other [Docs]. The lint `blanket_clippy_restriction_lints` flags the attribute form only [Docs]. A reviewer checks the manifest.
- **REQUIRED:** Run `CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --locked --keep-going` [Trial T7]. The command exits 101 on a denied lint and on any warning [Trial T7]. Fix the first failing crate, because `--keep-going` skips its dependents [Trial T7]. Do not add `--all-features` to this command [Unverified: T7 did not run it].
- **PROHIBITED:** Write `#![deny(warnings)]` in source or set `RUSTFLAGS` to `-D warnings` [Docs]. Use `CARGO_BUILD_WARNINGS=deny`, which Cargo respects from 1.97 [Docs]. The RUSTFLAGS form invalidates the build cache [Docs]. A `deny(warnings)` attribute breaks the build when a new lint appears.
- **REQUIRED:** Commit `clippy.toml` with the keys below and leave out `msrv`, because `rust-version` drives it [Docs]. The test allowances cover `#[test]` functions, helpers in `src/**/tests.rs` and a `#[cfg(test)] mod` [Trial T7]. A plain helper in `tests/<category>/main.rs` is not covered, so put it in a `#[cfg(test)] mod` or return `Result` [Trial T7].

```toml
too-many-lines-threshold = 50           # [Trial T7]
too-many-arguments-threshold = 3        # [Trial T7]
excessive-nesting-threshold = 4         # [Trial T7]
cognitive-complexity-threshold = 15     # [Trial T7]
allow-unwrap-in-tests = true            # [Trial T7]
allow-expect-in-tests = true            # [Trial T7]
allow-indexing-slicing-in-tests = true  # [Trial T7]
allow-panic-in-tests = true             # [Trial T7]
disallowed-methods = [{ path = "std::env::var", reason = "only the configuration module reads the environment" }]  # [Trial T23]
```

- **REQUIRED:** Use a virtual root manifest with members in `crates/*` [Docs]. Declare `[workspace.package]` and `[workspace.dependencies]` once and inherit them. Set `default-features = false` in `[workspace.dependencies]` and never override it in a member [Docs]. The Cargo pages disagree on the override rule, so the workspace value avoids the question [Docs].
- **REQUIRED:** Keep each feature additive. Enabling a feature must never disable behavior, and removing a default feature is a SemVer break. Check the combinations with `cargo hack check --feature-powerset --depth 2 --no-dev-deps --workspace --locked` [Unverified: not run, T12]. [MS M-FEATURES-ADDITIVE]
- **REQUIRED:** Build the docs with `cargo doc --workspace --no-deps --locked` [Unverified: T7 ran only `cargo doc -p <crate> --no-deps`]. With `CARGO_BUILD_WARNINGS=deny` [Trial T7], a broken intra-doc link exits 101. Without the variable the same link exits 0 with a warning [Trial T7].
- **REQUIRED:** Write a `build.rs` only when no macro or `const` does the job. Emit `rerun-if-changed` or `rerun-if-env-changed`, and write only under `OUT_DIR` [Docs]. Use no network [Policy]. Take any timestamp from `SOURCE_DATE_EPOCH` [Docs: reproducible-builds.org]. A build script runs arbitrary code at build time.
- **REQUIRED:** Build a reproducible release from the workspace root with `RUSTFLAGS="--remap-path-prefix=$PWD=/src --remap-path-prefix=$CARGO_HOME/registry/src=/cargo-registry" cargo build --release --locked` [Trial T22]. Set `CARGO_HOME` first, because the command expands it. Cargo documents no variable expansion in `.cargo/config.toml`, so pass `$PWD` in the variable [Docs]. The variable replaces every `rustflags` key of `.cargo/config.toml`, so repeat those flags in it [Trial T23]. Two builds from two directories then give equal `sha256sum` output [Trial T22].
- **PROHIBITED:** Embed `env!("CARGO_MANIFEST_DIR")` [Trial T22], `env!("OUT_DIR")` [Docs] or another absolute path in a shipped binary. The remap does not touch a compile-time path string [Trial T22]. Do not use `profile.trim-paths` before Cargo 1.101 [Docs].
- **REQUIRED:** Set `opt-level`, `lto`, `codegen-units`, `panic`, `strip` and `overflow-checks` in the release profile of the root manifest [Docs]. Cargo ignores a profile in a member manifest, and a package override cannot set `panic`, `lto` or `rpath` [Docs]. Record each value and its measurement in the merge request [Unverified: not measured].
- **PREFERRED:** Set `RUSTC_WRAPPER=sccache` and `CARGO_INCREMENTAL=0` in CI [Unverified: not run]. `sccache` cannot cache incrementally compiled crates [Docs]. A cache shortens CI builds.

## Domain Blocks

Each block covers one kind of project. A project of that kind follows its block and every general section of this standard. A rule starts with REQUIRED, PROHIBITED or PREFERRED.

### Command-Line Tools

Applies to a crate that ships a binary that users run from a shell.

- **REQUIRED:** Keep `src/main.rs` thin, as Code Layout and Formatting says. The unit sweep then covers all logic. The sweep report lists `src/main.rs` as the one file that leaves the coverage report. It leaves through `--ignore-filename-regex 'src/main\.rs'` on the line gate and on both exports [Trial T2, T23]. See Coverage, Exclusions.
- **REQUIRED:** Define arguments with the `clap` derive API, and enable only the `clap` features that the crate uses. The features `derive` and `env` are not default features, so enable them by name [Docs].
- **REQUIRED:** Parse arguments in unit tests with `try_parse_from`, never `parse`, and add one unit test that calls `CommandFactory::command().debug_assert()`. `parse` exits the process on a bad argument, and `debug_assert` runs the clap definition checks at test time.
- **REQUIRED:** Write data to stdout and diagnostics to stderr through writers that `run` receives, and point `tracing` output at stderr. The `tracing` formatter writes to stdout by default [Docs].
- **REQUIRED:** Treat `ErrorKind::BrokenPipe` on stdout as a clean exit, and test it with a pipe into `head -n1` [Unverified: not run]. Rust ignores SIGPIPE, so `println!` panics when the reader closes the pipe [Docs].
- **REQUIRED:** Return exit code 0 on success and 1 on a runtime error, and keep clap's code 2 for usage errors. Rust exits with 101 on a panic, so 101 always marks a defect [Docs].
- **REQUIRED:** Give a flag priority over the environment, the environment over the config file, and the file over the default. clap already ranks a flag over an environment variable over a default, and `hide_env_values` [Docs] keeps a secret out of help output.
- **REQUIRED:** Put each test that spawns the built binary with `assert_cmd` in `tests/integration/main.rs`. Run it by hand with `cargo nextest run -P integration --locked` [Trial T3]. See Test types.
- **PREFERRED:** Check CLI output with `insta` [Trial T15] or `trycmd` [Unverified: not run] snapshots. See Test types.

### Library Crates and Publishing

Applies to a crate that other crates import, published or internal.

- **REQUIRED:** Return the `thiserror` type of the library from each fallible public function, and never expose `anyhow::Error` in a public signature. A caller matches on a type, and `anyhow::Error` hides that type. [API C-GOOD-ERR, ANSSI LANG-ERRWRAP]
- **REQUIRED:** Name opt-in standard-library support `std`, and keep every feature additive as Build System and Tooling says. Cargo documents that features are additive, and removing a default feature is a breaking change [Docs]. [API C-FEATURE]
- **REQUIRED:** Follow the `rust-version` rules of Toolchain in each published library, and the `#[non_exhaustive]` rule of API Design.
- **REQUIRED:** Before each release, run `cargo publish --dry-run` [Docs] and `cargo package --list` [Docs], review the diff, and run `cargo semver-checks` as API Design says. A publish cannot be undone.
- **REQUIRED:** Keep `publish = false` until a registry exists (see Security and Supply Chain). A merge request that names a registry ends that rule for the crates that it names [Policy]. crates.io trusted publishing covers GitHub Actions and GitLab.com only, and the GitLab Cargo registry is labelled Experiment [Docs].

### Async Network Services

Applies to a long-running process that serves HTTP or gRPC on `tokio`.

- **PREFERRED:** Build services on `tokio` with `axum` for HTTP and `tonic` for gRPC, and use `hyper` only with a written reason. axum is a thin layer on `hyper`, and one `tokio` runtime serves both frameworks [Docs].
- **REQUIRED:** Set a timeout in code on each gRPC channel and each connection pool. Concurrency and Async requires the same for each HTTP client. tonic `Endpoint::connect_timeout` and `deadpool` have no default timeout, and a `deadpool` timeout also needs `.runtime(...)` [Docs].
- **REQUIRED:** Put a `tower_http` `TimeoutLayer`, a body limit and a concurrency limit on every public route. A request without a timeout can hang forever, and the axum `DefaultBodyLimit` allows 2MB unless a route sets another limit [Docs].
- **REQUIRED:** Retry only idempotent calls and set a retry budget, with the `backon` rule of Concurrency and Async. Retry counts compound across layers [Docs].
- **REQUIRED:** Pass the shutdown signal of Concurrency and Async to `with_graceful_shutdown` or `serve_with_shutdown`. Bound the wait below the orchestrator grace period. Kubernetes sends SIGKILL after 30 s by default, and dropping a tokio `Runtime` waits forever for blocking work [Docs].
- **REQUIRED:** Serve a process-only liveness check and a dependency readiness check, and add `grpc.health.v1` to each gRPC service. A liveness probe that checks a back end can cause cascading failures [Docs].
- **REQUIRED:** Keep `panic = "unwind"` [Trial T10] in a service, as Error Handling and Panics says. Under abort the process exits with code 134, and no `JoinError` arrives [Trial T10].
- **REQUIRED:** Call the axum `Router` with `tower::ServiceExt::oneshot` in unit tests, and bind `127.0.0.1:0`, never `0.0.0.0:0`, in integration tests. `oneshot` needs no socket, and a test with `wiremock` or `#[sqlx::test]` is an integration test [Unverified: not run].
- **REQUIRED:** Harden the outbound client. Set an explicit `User-Agent`, a redirect policy that never crosses schemes, a connection-pool/keep-alive bound and a response body-size limit. Reject hosts and IPs not on an allow-list at the URL boundary (SSRF). Keep TLS verification on and require TLS 1.2 or newer. Map every non-2xx response to a typed error. [Policy]
- **REQUIRED:** Bound gRPC messages and streams. Set tonic `max_decoding_message_size` and `max_encoding_message_size`, validate and limit request `Metadata`, and cap concurrent streams per connection. [Docs]
- **REQUIRED:** Bound HTTP input on the server. Set a header-count and header-byte limit, a URI/request-line length limit, validate `Content-Length` against the body, and cap decompressed body size on `gzip`/`brotli`/`deflate`. The axum default body limit covers the compressed bytes, not the decompressed size. [Policy]

### Embedded and `no_std` Firmware

Applies to firmware for a `no_std` target and to the logic crates that it uses.

- **REQUIRED:** Put branching logic in `no_std` library crates with no PAC, HAL or runtime dependency, and keep the firmware binary thin. The idiom `#![cfg_attr(not(test), no_std)]` [Docs] lets host tests run with `std`, so the coverage gate measures host runs only. See Platform Testing (RS-22).
- **PROHIBITED:** Do not run a bare `cargo test` in a firmware directory, and name the package and host triple with `cargo nextest run -P unit --locked -p <lib> --target <host-triple>` [Unverified: not run]. Cargo applies the `runner` of `.cargo/config.toml` to `cargo test` [Docs], so a bare run starts the flashing runner.
- **REQUIRED:** Give firmware its own workspace, or add `--exclude <fw>` to each `--workspace` command of the sweep. `default-members` does not limit `--workspace` [Trial T23]. Cargo reads `.cargo/config.toml` from the current directory and all parents, and `[profile.*]` sections apply only in the root manifest [Docs].
- **PROHIBITED:** Do not define `#[panic_handler]`, `#[global_allocator]` or a `critical-section` implementation in a library crate, and enable no `critical-section-*` feature there. The dependency graph holds exactly one panic handler and one allocator, and two critical-section implementations fail to link with duplicate symbols [Docs].
- **REQUIRED:** Build firmware crates for a Tier 2 target with the command of sweep item 20. Tier 2 embedded targets are build-tested only, so a runtime fault shows on a board and not in the build [Docs].
- **PROHIBITED:** Do not build for Xtensa targets, and do not use `-Z build-std` [Docs] in firmware builds. Xtensa is Tier 3 and needs a forked compiler, and `-Z build-std` needs nightly, which this standard reserves for named lanes [Docs]. [ANSSI DENV-STABLE, DENV-TIERS]
- **REQUIRED:** Set `opt-level` to `"s"` or `"z"` [Docs], `codegen-units = 1` [Docs], `debug = true` [Docs] and `panic = "abort"` [Trial T10] in the firmware `[profile.release]`. `debug = true` adds no flash bytes [Docs]. Tests ignore the `panic` key, so only a run of the built binary shows an abort [Trial T10].
- **REQUIRED:** Use `core` and `heapless` by default, and add `alloc` only with a recorded project decision. `heapless` containers carry no out-of-memory risk, and under `no_std` an allocation failure becomes a panic [Docs].
- **REQUIRED:** Confine `unsafe`, `#[unsafe(no_mangle)]` [Trial T7] and `#[unsafe(link_section)]` [Docs] in firmware to one module. Mark it as the `expect` rule of Unsafe Code and Undefined Behavior says. The firmware crate cannot carry `#![forbid(unsafe_code)]`, because `expect` fails with E0453 in a crate that has `forbid` [Trial T7].
- **REQUIRED:** Write each driver generic over the `embedded-hal` 1.0 [Docs] traits, and take `SpiDevice` rather than `SpiBus` in SPI drivers. The driver then runs on any HAL and on the host under a library double, and a `SpiDevice` driver can share its bus [Docs].
- **PREFERRED:** Use Embassy for new async firmware, and use RTIC v2 [Docs] only where the project needs static-priority analysis. Embassy compiles tasks to heap-free state machines. The Rust support of Zephyr and FreeRTOS is limited, so this standard names no real-time operating system [Docs].
- **PROHIBITED:** Do not use `cargo embed`, `cargo flash` or `probe-run` [Docs] in new firmware projects. `probe-rs run` is the supported runner. The crates `cargo-embed` and `cargo-flash` are deprecated stubs, and the `probe-run` repository is archived [Docs].

### FFI and Android

Applies to a crate that crosses a C ABI, a Java Native Interface (JNI) boundary or an AOSP module boundary.

- **REQUIRED:** Write each extern block and each exported symbol in the 2024 form of Language Standard and Forbidden Constructs. Add a `// SAFETY:` comment, as Unsafe Code and Undefined Behavior says. Edition 2024 rejects the old forms of both [Trial T7].
- **REQUIRED:** Use only primitives, `#[repr(C)]` types and `#[repr(transparent)]` types in exported signatures, and take a foreign enum as an integer. `String`, `Vec` and trait objects have no stable C layout, and an invalid foreign `bool` or enum value is undefined behavior. [ANSSI FFI-CTYPE]
- **REQUIRED:** Check each raw pointer for null before use, or type it as `Option<&T>` or `Option<NonNull<T>>`. A null `&T`, `Box<T>` or `extern fn` is undefined behavior. Clippy denies a safe exported function that dereferences a raw pointer, through `not_unsafe_ptr_arg_deref` [Docs]. [ANSSI FFI-CK-PTR-VALID]
- **REQUIRED:** Before `slice::from_raw_parts`, treat null with length 0 as empty and reject null with a longer length. `from_raw_parts` needs a non-null, aligned pointer even for length 0, and a total size of at most `isize::MAX`.
- **REQUIRED:** Free each value on the side that allocated it, and pair every `*_new` with one `*_free` that accepts null. Memory from `Box::into_raw` or `CString::into_raw` returns to Rust only through `from_raw` on the same type.
- **REQUIRED:** Return a `#[repr(i32)]` status code from each exported C function, and write results through checked out-parameters. A Rust `Result` has no stable C layout, so an integer status code carries the error.
- **REQUIRED:** Assert `Send + Sync` at compile time for each handle that foreign threads call, and unregister each callback before its owner drops. Raw pointers are neither `Send` nor `Sync`, and a callback can run on a foreign thread after its owner is gone.
- **REQUIRED:** Name the one `unsafe` module of Unsafe Code and Undefined Behavior `ffi` or `sys`. Wrap each `bindgen` output in a safe API. The core crate then carries `#![forbid(unsafe_code)]` [Trial T7]. [ANSSI FFI-SAFEWRAPPING]
- **REQUIRED:** In a Cargo build, never write bindings or C headers by hand. Generate bindings with `bindgen` [Unverified: not run] and headers with `cbindgen` 0.28.0 or newer [Docs]. Trial T23 generated a header from an `#[unsafe(no_mangle)]` function with `cbindgen` 0.29.4 [Trial T23]. A generator keeps declarations in step with the C side, and `cbindgen` 0.28.0 parses unsafe attributes [Docs]. [ANSSI FFI-AUTOMATE, FFI-CAPI]
- **REQUIRED:** Pick the binding tool for each seam, with UniFFI or `jni` for Kotlin and `cxx` for C++, never `autocxx`. UniFFI needs JNA 5.12.0 or newer [Docs], so use `jni` 0.22.2 or newer [Docs] when no JNA dependency is allowed.
- **REQUIRED:** Cache each `jclass` as a global reference in `JNI_OnLoad`, and never share a `JNIEnv` between threads. `FindClass` on an attached native thread uses the system class loader, and a `JNIEnv` is valid on one thread only [Docs].
- **REQUIRED:** Build AOSP Rust code with Soong `rust_*` modules, not Cargo, and edit no generated `Android.bp`. Soong device builds use `-C panic=abort`, and the default edition is 2021 [Unverified: AOSP tree not read]. A crate follows that edition until `edition: "2024"` builds [Unverified: needs the AOSP tree].
- **REQUIRED:** Build app libraries with `cargo ndk` [Unverified: needs NDK] on NDK r28 or newer [Unverified: needs NDK]. Check each `.so` with `llvm-objdump -p` [Unverified: needs NDK] for `2**14` alignment. NDK r28 and newer link 16 KB aligned by default [Docs], and `zipalign -c -P 16 -v 4` [Unverified: needs NDK] checks the APK. The sweep runs this check as item 21.

### Desktop GUI (craft-libs + egui)

Applies to a desktop application with a graphical user interface.

- **REQUIRED:** Build the GUI on the `craft-libs` stack with egui immediate-mode UI: `craft-libs` (facade, `use craft::prelude::*`), `egui`, `eframe`, and the `wgpu` renderer. Pin one craft-libs `rev`, repeat the egui/winit `[patch.crates-io]` forks, commit `Cargo.lock`, and build `--locked` [Docs]. Follow `runbooks/ui-porting-runbook.md` for the porting method and the harness.
- **PROHIBITED:** Use the `glow`/`egui_glow` renderer feature. `wgpu` is the eframe default; `glow` is an opt-in binary-size trade, never the product backend [Docs].
- **PROHIBITED:** Embed a web browser, a webview or an HTML/CSS/JS engine in the window or process. No `egui_webview`, `wry`, `tao`, `webkit2gtk`, `webview-sys`, `servo`/CEF, or a platform webview. Show web content only through native egui rendering or `ctx.open_url` (the default OS browser). A single-surface, keyboard-first craft app gains a second runtime and windowing layer from an embedded engine for no benefit [Policy].
- **REQUIRED:** Provide accessibility through AccessKit, never a web stack. Keep the eframe `accesskit` feature and call `ctx.enable_accesskit()` exactly once at install; do not rely on the eframe build to do it [Docs]. Give every input an accessible name and every command a stable `egui::Id`.
- **REQUIRED:** Land the automation harness before the first screen. Use the craft `ui-testing` `Fixture` semantic tests under `cargo nextest -P unit`, `egui_kittest` `snapshot`+`wgpu` snapshots in `tests/ui/` under a `ui` nextest profile, and the live craft `automation` control channel. Drive every command target by its frozen `Action` id, never a pixel. [Unverified: the exact `craft::ui::testing::{Fixture, Frames}` API and the `InstallSpec::new(ShellInfo::default(), Arc::new(NoWindows))` signature are read from the runbook, not the craft-libs public docs.]
- **REQUIRED:** Keep exactly two real-window smokes — open/quit and the control channel — run by hand under `xvfb-run` on Linux. Add the `ui` profile stage and a release `cargo check` to `scripts/validate-rust.sh` [Docs]. Do not add a second windowed suite.
- **REQUIRED:** Test UI snapshots against one golden host with per-OS thresholds, never per-OS goldens or skips. Regenerate only on the golden host with `UPDATE_SNAPSHOTS=force cargo nextest -P ui --locked` [Docs].

## Testing Requirements — RS-1 … RS-24

Coverage of executed lines measures execution, not behavior. A test can run every line and still miss a bug. Vacuous assertions, an untested `match` arm or a mock that accepts any argument cause this. The rules below close that gap. The sweep gates on 90% line coverage and 90% branch coverage (RS-13). RS-2 to RS-12 keep assertions meaningful. RS-1 is an advisory composite.

Tests run under `cargo-nextest`. `cargo-llvm-cov` measures coverage on a dated nightly. `jq` reads the branch number. The Toolchain section lists each version.

This section defines each rule once. The later sections hold the commands, the checks and the details:

- Test categories and enforcement: RS-15, RS-16, RS-21.
- Mocks: RS-10, RS-11, RS-17 to RS-20.
- Code-complete loop (per file): RS-14.
- Coverage: RS-1, RS-13.
- Platform Testing: RS-22 to RS-24.

**RS-1 Logic Coverage Score, advisory.** The sweep reviewer computes the advisory Logic Coverage Score (LCS). The target is at least 85. A low LCS never fails a run. The writer does nothing. **Why:** the branch number comes from the gate run, and only the sweep makes that run. [Policy]

**RS-2 No vacuous assertions.** Use `assert_eq!` with an expected value, and `assert!(matches!(..))` for a variant. Never end a test with a lone `is_ok()`, `is_some()` or `!is_empty()`. Use `#[should_panic]` only with `expected = "<text>"`, never on a `Result` test. Never make a mock-call check the only assertion. **Why:** a lone `is_ok()` passes for every `Ok` value, and a bare `#[should_panic]` passes for every panic. [Policy]

**RS-3 Per-branch tests.** Test both outcomes of each `if`, `if let`, `while`, `let ... else`, `&&`, `||` and match guard. Test each `match` arm and each `?` error site. **Why:** rustc gives `match` arms and `?` no branch entry, so the branch gate cannot see an untested arm. [Trial T1]

**RS-4 Boundary tests.** Test the boundaries: integer `MIN`, `MIN+1`, `MAX-1`, `MAX`, zero and overflow through `checked_*`. Test empty, one and many for collections, and `None`, `Some` and `Some(empty)`. **Why:** an off-by-one error shows only at an edge value. [Policy]

**RS-5 Negative-path tests.** Give each `Err(..)` return site and each documented panic a test for the exact variant or the `expected` text. Grep the code for `Err(`, `?`, `panic!` and `expect(`. **Why:** `is_err()` passes when the code returns the wrong variant. [Policy]

**RS-6 Resource and drop tests.** Test each type that holds a resource or implements `Drop` on the success path and on each early-error path. **Why:** an early return is the path that skips cleanup. [Policy]

**RS-7 Unsafe and Miri.** Run each `unsafe` block in a unit test under Miri at the sweep. Stop and ask before writing any `unsafe`. **Why:** Miri reports undefined behavior that a normal test run misses. [Trial T23]

**RS-8 Single-act tests.** Write one Arrange, one Act and one assertion block per test. No `if`, `for` or `while` in a test body. Write one test per case: a plain `#[test]`, or one `#[case]`/`#[test_case]` row of an allowed table (RS-16), which expands to its own `#[test]` and introduces no branching. **Why:** a failure then names one case, and the count check reads the `cargo nextest list` output, where each expanded case appears as its own test. [Trial T3]

**RS-9 Test names.** Name each test `test_<unit>_<scenario>_<expected>`. A unit test name is its full path, so keep it unique per module. **Why:** the single-test command selects a test by its full path. [Trial T14]

**RS-10 Mock discipline.** Mock each boundary with `mockall` and never an internal module. Put the trait at the boundary. Follow the rules in Mocks. **Why:** a mock replaces I/O, and an internal module runs as real code. [Policy]

**RS-11 Mock argument verification.** Give each `expect_*` an exact `.with(..)` matcher and an exact `.times(n)`. **Why:** the exact form makes the mock check the call, not only return a value. [Trial T23]

**RS-12 Decision tables.** For N independent booleans, write up to 2^N cases. If N is above 4, stop and ask before writing the 2^N cases. **Why:** the case count doubles with each boolean, so a human decides if a large table pays off. [Policy]

**RS-13 Coverage gate.** Gate unit coverage on the nightly lane at **90% or better**: line at least 90 and branch at least 90, each checked alone; a project may raise the floor. The Coverage section holds the lane. **Why:** stable Rust measures no branches, so the branch gate runs on one dated nightly. [Trial T1, T2]

**RS-14 Tests first (mandatory TDD).** Write the failing tests of a file before the code of that file, as the code-complete loop says. A commit holds passing tests only. Commit once per group, when the group is complete. Never commit a failing test and never make a red-evidence commit. **Why:** the global standard requires test-driven development. [Policy]

**RS-15 Test placement.** Place unit tests in `src/**/tests.rs` and the others in `tests/<category>/main.rs`. Never write an inline `mod tests { }` body, `autotests = false`, `[[test]]` or `required-features`. Two exceptions: the `[[test]] name = "functional" harness = false` entry of a firmware crate (see Platform Testing), and a desktop-GUI crate's `[[test]] name = "ui"` entry with `tests/ui/main.rs` and a `[profile.ui]` (see Desktop GUI). Create a profile and its directory together. **Why:** an inline body adds test lines to the file total, and a profile without its directory breaks every nextest command. [Trial T3, T4]

**RS-16 No skips.** Never use `#[ignore]` or a `cfg` gate on a test, and never a macro that makes tests except the three allowed test-generating forms: `proptest!`, `rstest` (`#[rstest]` with `#[case]`/`#[values]`; `#[fixture]` is a helper attribute and makes no test), and `test-case` (`#[test_case]`). Each allowed form expands into real `#[test]` fns that `cargo nextest list` sees, so Check 2 counts them. A hardware test returns `Err` from `require_env`. Never `return` early from a test. **Why:** each of these lets the run pass with a test missing. [Trial T3]

| Permitted | Not permitted |
|---|---|
| plain `#[test]` | `#[ignore]` |
| `#[rstest]` with `#[case]`/`#[values]` (`#[fixture]` alongside) | a `cfg` or `cfg_attr` gate on a test (except `#[cfg(test)] mod tests;`) |
| `proptest!` (unit tests only) | a `macro_rules!`/proc-macro test maker outside the three allowed crates |
| `test-case` `#[test_case]` | a bare `return` in a test |

The test is simple: does every case a form creates appear in `cargo nextest list`? A case table passes, because each `#[case]` becomes its own test. An `#[ignore]`, a `cfg` gate and a hand-rolled macro can hide a case from that list, which is why they are banned.

**RS-17 Async tests.** Write async unit tests with `#[tokio::test]`. Use `start_paused = true` with the tokio `test-util` feature. Use `tokio_test::io::Builder` and `tower-test` for I/O and services. Never sleep in real time. **Why:** a paused clock ran a 3600 s `sleep` in under 5 s of wall time. [Trial T5]

**RS-18 Environment variables.** Never call `set_var` or `remove_var` in a unit test. Pass the value as an argument. **Why:** edition 2024 needs `unsafe` for `set_var` [Trial T22] and for `remove_var` [Docs]. The command `cargo test` leaks the value into other tests [Trial T22].

**RS-19 Clock, randomness and files.** Replace the clock with a paused tokio clock, randomness with a seeded `StdRng`, and files with a `TempDir`. `mock_instant` is legal [Unverified: not run]. **Why:** each gives the same result in every run. [Trial T5]

**RS-20 HTTP clients and servers.** In a unit test, mock the HTTP client trait. A loopback server (`wiremock`, `httpmock`, `mockito`) makes an integration test. Testing one's own server: `tower::ServiceExt::oneshot` on the `Router` is a unit test; a loopback-bound own-server test is an integration test. **Why:** a loopback socket is a real local component. [Unverified: not run (T18)]

**RS-21 No doctests.** Write no doctest. Set `doctest = false` in the `[lib]` table of each crate with `src/lib.rs`, and never add `[lib]` to a bin-only crate. Use only `text`, `sh`, `console` or `toml` fences, and run the doctest audit. **Why:** the key only changes what a bare `cargo test` selects, so rustdoc still compiles other fences. [Trial T6]

**RS-22 Embedded host-first.** Embedded: test `no_std` logic on the host first. Run device tests as functional tests that fail when the board is missing. **Why:** the host owns the gate, and a device run has no coverage target. [Unverified: not run (T19), needs hardware]

**RS-23 FFI seams.** FFI: test the Rust side of each seam in a unit test. Run Miri on the seam. Check header drift in the sweep. **Why:** a unit test sees the Rust side only, and a header can drift from the code [Trial T23]. The seam tests themselves are [Unverified: not run (T20)].

**RS-24 Android functional runs.** Android: run device tests as functional tests (`cargo ndk-test` or `atest`) by hand. **Why:** the sweep never starts a functional test. [Unverified: needs the NDK and a device]

## Test categories and enforcement

Every test belongs to exactly one of five categories: unit, functional, integration, scaling or ui.

In this policy, functional is a test category for tests that run on real hardware or on a separate simulator tool. ISTQB uses functional testing for a test type that applies at every level, including unit tests.

Cargo calls every file under `tests/` an integration test. In this policy, integration is a test category for tests that use real local components. So `tests/functional`, `tests/integration` and `tests/scaling` are all Cargo integration tests, in three different categories.

| Category | May touch | Mocks allowed | Where it runs | Marker or tag | Directory | Coverage target |
|---|---|---|---|---|---|---|
| unit | The code under test. Never hardware. An isolated temporary directory is allowed. | Required at each boundary the test crosses. Library mocks only. | Every CI sweep. | `unit` (nextest profile) | `src/**/tests.rs` | 90% line and 90% branch |
| functional | Real hardware, or a separate simulator tool. | Never. | By hand on real hardware. A project may also run it in CI. The sweep never starts it. It is never skipped. It fails when its hardware or its environment variable is missing. | `functional` (nextest profile) | `tests/functional/main.rs` | None |
| integration | Real local components: files, loopback sockets and a local database. No hardware. | Only at external-service edges. | By hand, in its own process. Never in CI. Use it only if needed. | `integration` (nextest profile) | `tests/integration/main.rs` | None |
| scaling | Load, volume and soak runs on local components. No hardware. | Only at external-service edges. | By hand, in its own process. Never in CI. Use it only if needed. | `scaling` (nextest profile) | `tests/scaling/main.rs` | None |
| ui | egui snapshot and widget tests through `egui_kittest` on a renderer. No real window. | Never. | By hand on one golden host. The sweep never starts it. | `ui` (nextest profile) | `tests/ui/main.rs` | None |

Rules for the table:

- Mark each test with exactly one category tag. A test with no category tag, or with two, is an error.
- Give each category its own directory, named after the category. In Rust the directory is `src/**/tests.rs` for unit tests and `tests/<category>/main.rs` for the others.
- Run each category in its own process. Never run unit tests and functional tests together.
- CI runs unit tests only. A project may state that a functional job also runs in CI.
- Integration and scaling tests never run in CI.
- Only unit tests carry a coverage target.
- In a unit test, mock each boundary that the test crosses: I/O, network, hardware, clock, randomness and other processes. Use real instances for internal modules.
- A unit test may use an isolated temporary directory (`tempfile::TempDir`), because it touches no hardware and no shared state.

### Test types

A type names the purpose or the style of a test. A category names what the test touches. A type tag sits next to exactly one category tag. A type tag alone is an error. In Rust, a type tag is a nested module name inside the category location.

| Type | Home category | Placement rule |
|---|---|---|
| property | unit | Allowed as a type inside unit tests. It may also sit next to integration or functional when the property body drives real components or hardware. |
| behavioral | unit, integration or functional, by what the steps do | A style, not a scope. Steps that use only library mocks make a unit test. Steps that start real local components make an integration test. Steps that drive hardware or a separate simulator tool make a functional test. |
| mutation | none | A sweep-time measurement of the unit category. It is not a test file. It has no directory, no marker and no tag. The sweep records the mutation score. The score is advisory and has no threshold. |
| snapshot | unit | Allowed in every language. A snapshot library must manage the reference file, for example Paparazzi, Roborazzi or Vitest snapshots. Unit when the subject is in-memory output. Integration or functional when the test needs a browser, a renderer or a device. An egui snapshot through `egui_kittest` uses the `ui` category (see Desktop GUI). A screenshot test that runs on the JVM with no emulator, such as Paparazzi or Roborazzi, counts as unit. A hand-written comparison with a committed reference file is a golden test and is banned. |
| regression | The category of the test it tags | ISTQB treats regression testing as a reason to run tests again, not as a kind of test. Put a bug-fix test in the category that matches its scope. Prefer a unit test. |
| smoke | The category of the test it tags | A tag on a chosen subset of existing tests. ISTQB gives no formal definition. |
| sanity | The category of the test it tags | ISTQB CTFL v4.0.1 does not define it. Use it only as a type tag. |
| e2e | functional | Functional when the test needs real hardware, a full device image or a separate simulator tool. Integration when only real local components take part. |
| acceptance | functional | Same rule as e2e. |
| contract | integration | Integration when the provider runs locally. Functional when the provider is a real device or a remote service. |
| performance | functional | Functional when the test measures on real hardware. A timing check never belongs in unit, because timing is not deterministic. Load, volume and soak runs on local components are the scaling category, not a type. |

Rules for the table:

- Smoke, sanity, regression, e2e, acceptance and contract are type tags only. They are never a category, a directory or a CI job name.
- The type tag names are the words in the first column. Mutation has no tag.
- Golden, pin and characterization tests are banned. A golden test is a hand-written comparison with a committed reference file.
- A snapshot test is not a golden test, because a snapshot library manages the reference file. The golden ban does not cover it.
- The registry keeps only the types in this table. A project may add a type with one line in its own docs.

Rust rules for types:

- A type module outside a category location cannot exist, because the location is the category. No check for type module names exists yet [Unverified: not designed].
- Select a type with the anchored filter `test(/(^|::)<type>::/)` [Trial T15]. The bare form `test(property::)` also selects `my_property::` [Trial T15]. Add `-P <category>` to the command, because the default `none()` filter is intersected with `-E` [Trial T14].
- **property.** Use `proptest` in unit tests only, so that no two `tests/<category>` binaries share `tests/proptest-regressions/main.txt` [Trial T15]. `proptest!` is one of the three allowed test-generating forms (RS-16). Its cases appear in `cargo nextest list` like any other test, but a reviewer still checks each `proptest!` block by hand, because the list cannot show whether the block asserts a real invariant [Unverified: T3 ran only `macro_rules!`]. Commit `proptest-regressions/` and `tests/proptest-regressions/`. Run tests from the package root, because a run from outside the workspace skips the seeds without a message [Trial T15]. For an archive run, pass `--workspace-remap` [Trial T15].
- **snapshot.** Use `insta`. Set `INSTA_UPDATE=no` in the sweep and in CI, so that no `.snap.new` file appears [Trial T15]. Never set `INSTA_FORCE_PASS`, because it turns a mismatch into a pass [Trial T15]. Write a new baseline once with `INSTA_UPDATE=always` and commit it [Trial T15]. Ignore `*.snap.new` in Git [Policy]. `trycmd` counts as snapshot [Unverified: not run].
- **mutation.** Run `cargo mutants --test-tool=nextest --cargo-arg=--profile=unit --cargo-arg=--locked` at the sweep [Trial T23]. Exit 2 means missed mutants and is advisory. Exit 4 means a failing baseline and fails the sweep. Exit 0 is clean [Trial T15]. A run without the profile argument finds 0 tests in a workspace with a `none()` default profile, and exits 4 [Trial T23]. A thin `main` shows one missed mutant, `replace main with ()` [Trial T23].
- **integration.** A test that spawns the built binary with `assert_cmd` is integration and never runs in CI [Policy].
- **scaling.** A bench in `benches/` maps to scaling and runs by hand with `cargo bench` [Unverified: not run]. A `#[test]` in `benches/` or `examples/` never runs [Trial T3].

### Rust layout and nextest profiles

Location is the tag, so a test has one tag. Check 1 rejects a test target outside the category directories. Check 3 rejects a `#[test]` in `benches/`, `examples/` or a `src/` file other than `tests.rs`. The file `.config/nextest.toml` sets `nextest-version`, a default profile that selects nothing, and one profile per category [Trial T3]:

```toml
nextest-version = "0.9.150"           # floor, the exact pin is the install in Toolchain [Trial T3]

[profile.default]
default-filter = "none()"             # [Trial T3]

[profile.unit]
default-filter = "kind(lib) | kind(bin) | kind(proc-macro)"   # [Trial T3]

[profile.functional]
default-filter = "kind(test) & binary(=functional)"           # only with tests/functional [Trial T3]

[profile.ui]
default-filter = "kind(test) & binary(=ui)"                   # only with tests/ui [Docs]
```

| Profile | Filterset | Binary id |
|---|---|---|
| `unit` | `kind(lib) \| kind(bin) \| kind(proc-macro)` | `<crate>` |
| `functional` | `kind(test) & binary(=functional)` | `<crate>::functional` |
| `integration` | `kind(test) & binary(=integration)` | `<crate>::integration` |
| `scaling` | `kind(test) & binary(=scaling)` | `<crate>::scaling` |
| `ui` | `kind(test) & binary(=ui)` | `<crate>::ui` |

All filtersets and binary ids: [Trial T3].

- Add `[profile.functional]`, `[profile.integration]`, `[profile.scaling]` and `[profile.ui]` in the same commit as `tests/functional`, `tests/integration`, `tests/scaling` and `tests/ui` (RS-15). The example shows the form. Write only the profiles whose directory exists. A profile whose binary does not exist makes every nextest command exit 96, including `list` and `run -P unit` [Trial T3].
- Declare a unit test module in its parent as `#[cfg(test)] mod tests;`, with the body in `src/<module>/tests.rs` (RS-15) [Trial T4].
- Check 1 of the category check reports each ignored test (RS-16) [Trial T3].
- A target with `required-features` is skipped by `cargo test --workspace` with no message and exit 0 [Trial T3].
- CI runs `-P unit` only. A bare `cargo nextest run` exits 4 on purpose [Trial T3].
- Bare `cargo test --workspace` runs all four categories in one process. The sweep never runs it. A cargo `[alias]` cannot replace it [Trial T3].
- Pin nextest by exact version. The `list` JSON has no published schema [Docs]. Re-run the category check on the new version at each nextest bump [Trial T3].
- Test code and lints: the `clippy.toml` allowances of Build System and Tooling cover `#[test]` functions, helpers in `src/**/tests.rs` and a `#[cfg(test)] mod`. A plain helper in `tests/<category>/main.rs` needs a `#[cfg(test)] mod` or a `Result` return [Trial T7].

Exit codes seen in the trials:

| Situation | Exit code | Evidence |
|---|---|---|
| Bare `cargo nextest run` with a `none()` default | 4 | Trial T3 |
| No test matches the filter | 4 | Trial T14 |
| Typo in `binary_id(...)` | 94 | Trial T14 |
| A profile names a missing binary | 96 | Trial T3 |
| A failing test, or a `Result` test that returns `Err`, under nextest | 100 | Trial T3, T10 |
| The same failure under `cargo test` | 101 | Trial T3, T10 |
| `cargo test` with no match | 0 | Trial T14 |
| `cargo nextest run --doc` | 2 | Trial T6 |

### Failing instead of skipping

A functional test fails when its hardware or its environment variable is missing. It never skips. Use a helper that returns `Err`, and a `Result` test that uses `?`. The signature and the `?` form ran [Trial T3]. The body below is a sketch:

```rust
fn require_env(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|_| format!("environment variable {name} is not set"))
}
```

With the variable missing, the test fails with exit 100 under nextest and 101 under `cargo test` [Trial T3]. A test with `if var.is_err() { return; }` shows PASS with the variable missing, so never write it [Trial T3].

### Category check

The sweep lists the tests as JSON with this command [Trial T3, T23]:

```
cargo nextest list --workspace --message-format json --ignore-default-filter --locked > <out>/list.json
```

- Keep `--ignore-default-filter`, because the default `none()` filter empties the list. `-E 'all()'` does not help [Trial T3].
- Never add `--all-targets`. The list then holds `bench` and `example` kinds, and check 1 fails [Trial T3].

Then the sweep runs three checks. The wrapper is a project script. It prints each finding and exits 1 on any finding [Trial T3].

**Check 1, JSON.** Run this `jq` program on `<out>/list.json` [Trial T3, T23]:

```
.["rust-suites"] | to_entries[] | .value as $s | (
  (if $s.status != "listed" then "suite not listed: \($s["binary-id"])" else empty end),
  (if ($s.kind | IN("lib","bin","proc-macro","test") | not) then "unknown kind \($s.kind)" else empty end),
  (if $s.kind == "test" and ($s["binary-name"] | IN("functional","integration","scaling","ui") | not) then "stray test target: \($s["binary-id"])" else empty end),
  (if $s.status == "listed" and $s.kind != "bin" and ($s.testcases | length) == 0 then "empty suite: \($s["binary-id"])" else empty end),
  ($s.testcases | to_entries[] | select(.value.ignored == true) | "ignored test: \(.key)"))
```

A `bin` suite with no tests, such as a thin `src/main.rs`, is not a finding. Without the `bin` exemption, every thin `main.rs` fails the check [Trial T23].

The wrapper also holds a list of required categories. The default is `unit`. A required category with no suite is a finding [Trial T3].

**Check 2, count.** The authoritative count is the `cargo nextest list` JSON from Check 1: it lists
every expanded test, including cases a macro generated (`proptest!`, `#[rstest]`/`#[case]`,
`#[test_case]`). Compare each category's listed suite with the test attributes in its directory; the
two must agree. The arithmetic for a case table is: one `#[rstest]` attribute with N `#[case]` rows is
N listed tests, so the list is authoritative and the source attributes are not. A literal source `grep`
is a fallback only, because it counts the `#[rstest]` attribute once and therefore yields a lower bound,
not a contradiction:

```
grep -rEh --include='*.rs' '^[[:space:]]*#\[((tokio::)?test|rstest|test_case)\]' <dir>... | wc -l
```

- Name `<dir>` as every `src` directory for unit tests, and as `<crate>/tests/<category>` for the others [Trial T3, T23].
- A `macro_rules!` test maker gives a false alarm (2 attributes, 3 listed tests) [Trial T3]. Prefer the nextest list, which sees every generated case [Docs].

**Check 3, layout.** The check fails on any of these [Trial T3]:

- An entry under `tests/` that is not `functional`, `integration` or `scaling`.
- A `[[test]]`, `autotests` or `required-features` key in a `Cargo.toml`. A firmware crate may hold the one entry `[[test]] name = "functional" harness = false` (see Platform Testing).
- A `#[cfg`, `#![cfg`, `#[cfg_attr` or `cfg!(` in `tests/<category>/*.rs` or `src/**/tests.rs`, except `#[cfg(test)]`.
- A `#[test]` in `benches/` or `examples/`.
- A `#[test]` or `#[tokio::test]` attribute in a `src/` file whose name is not `tests.rs`. The command `grep -rEl --include='*.rs' '^[[:space:]]*#\[(tokio::)?test(\]|\()' <crate>/src | grep -v '/tests\.rs$'` prints each such file [Trial T23].
- A `mod tests {` body in `src/` [Trial T4].

What the checks catch and what stays open [Trial T3]:

| Hole | Caught by |
|---|---|
| A `#[cfg(feature = "x")]` on a test | Count check |
| A `cfg(target_os = ..)` unit test | Count check and grep |
| A whole-file `#![cfg(feature)]` | Count check, empty suite and grep |
| `cfg!(...)` in a test body | Grep |
| `#[cfg_attr(feature, test)]` | Grep only |
| A `required-features` target | Check 3 only |
| An orphan file in `tests/functional` | Count check |
| A stray `tests/foo.rs` or an `#[ignore]` | Check 1 |
| A `#[test]` in a `src/` file other than `tests.rs` | Check 3 |
| A macro-made test outside the allowed forms (`proptest!`, `#[rstest]`, `#[test_case]`), or a gate that is true during the sweep | Open. A reviewer finds it. |
| A bare `return` in a test body | Open. A reviewer finds it. |

### Doctests

Doctests have no category tag and run outside nextest. The standard bans them (RS-21) [Trial T6].

- Set `doctest = false` in the `[lib]` table of each crate that has `src/lib.rs`. Never add a `[lib]` table to a bin-only crate, because `cargo build` then fails with `can't find library` [Trial T6].
- The key only changes what a bare `cargo test` selects. `cargo test --doc` still runs every doctest [Trial T6]. Nextest has no doctest mode [Trial T6].
- Write doc examples only as `text`, `sh`, `console`, `toml` or other unknown-tag fences [Trial T6].
- Never write a bare fence, `rust`, `no_run`, `compile_fail`, `should_panic`, `ignore` or an indented code block. Rustdoc compiles all of them except `ignore`, which is a skip [Trial T6].
- Docs of a `[[bin]]` target are never doctested. `cargo test --doc` in a bin-only crate exits 101 with `no library targets found` [Trial T6].
- The sweep audit (item 14) fails on any `running [1-9]` line of `cargo test --doc`.

## Formal verification (Kani)

Kani is a bit-precise bounded model checker for Rust, built on CBMC. It proves a property for every
input of a `kani::any::<T>()` value up to a bound, rather than sampling as a unit or property test
does. It proves panic-freedom, arithmetic overflow, out-of-bounds access, and the harness's own
`kani::assert!` invariants for pure logic. Async (`async`/`.await`) and FFI are unsupported: Kani
compiles an `await` as sequential and an unsupported construct as `assume(false)`, so they are out
of scope.

- **REQUIRED:** Run Kani on the pure, dependency-free leaf logic — parsers, validators, config
  resolution, identifier grammars, and numeric arithmetic — as a **scheduled** verification lane,
  never the per-PR unit gate. Kani can be slow; scope each run to one module and pass one harness
  per `cargo kani --harness …` so a slow proof does not gate the rest. [Docs]
- **REQUIRED:** Gate every harness with `#[cfg(kani)]` and `#[kani::proof]`, so `cargo build`,
  `cargo test`, `cargo clippy` and the coverage lane never compile it. Bound symbolic strings with
  `kani::any_where(|s| s.len() <= N)` to keep the solver tractable. [Docs]
- **REQUIRED:** Install the pinned verifier with `cargo install --locked kani-verifier` and
  `cargo kani setup`; setup fetches prebuilt CBMC and a pinned nightly into `~/.kani`. Pin the
  version. [Docs]
- **PROHIBITED:** Run Kani on `async` or FFI modules, or rely on it for functional behavior. It
  proves a property over a bounded input domain; it does not run the real system. [Docs]

Kani is a type and technique, not a test category. It complements the other techniques: `proptest`
samples, `cargo-mutants` audits the tests, `insta` snapshots, `miri` covers `unsafe`, and Kani
proves panic-freedom and invariants over all inputs up to the bound.

## Mocks

Take every test double from the mock library of the language. In Rust the library is `mockall` 0.15.0 [Trial T5].

- A hand-written fake is any test double that you author as code in the test tree of a repo.
- Never write a fake, stub, rig, world or harness class in a unit test.
- A closure that you pass as a callback argument is a plain value, not a test double.
- Never use a mock in a functional test.
- A simulator that a repo builds lives in its own directory. It counts as a tool, not as a test.

The legal `mockall` idioms:

| Idiom | Use | Evidence |
|---|---|---|
| `#[automock]` | Mock a trait of the same crate | Trial T5 |
| `#[cfg_attr(test, mockall::automock)]` | Mock visible to unit tests only | Trial T5 |
| `#[double]` from `mockall_double` | Swap a type for its mock in unit tests | Trial T5 |
| `mock!` | Declare a mock where `#[automock]` cannot reach | Unverified: not run |
| `expect_<method>()` with `returning`, `return_const` and `return_var` | Program a result | Trial T5 |

Library doubles stay legal:

| Double | Use | Evidence |
|---|---|---|
| `tokio_test::io::Builder` | Script the reads and writes of `AsyncRead` and `AsyncWrite` code. A wrong write script panics with an assertion. | Trial T5 |
| `tower_test::mock::pair` | Answer a `Service` call with `handle.allow(1)`, `next_request()` and `send_response()`. | Trial T5 |
| `tokio::time` pause | Skip real waiting. Use `#[tokio::test(start_paused = true)]`. | Trial T5 |
| `embedded-hal-mock` | Expectation-based doubles for embedded-hal traits. The crate needs `std`. | Unverified: not run |
| `mock_instant` | A mock clock. | Unverified: not run |

Banned forms [Policy]:

- `faux`.
- A hand-written `impl Trait` for a test, anywhere in the test tree. It is a hand-written fake.
- A `Mocked` enum variant in a production type.

**Plain values.** A closure argument, a seeded `StdRng` (`StdRng::seed_from_u64(7)`) and a `TempDir` are values, not doubles [Trial T5].

**Trait seam (RS-10).** SIMPLECODE Rule 4 bans an interface with one implementation. The Rust standard makes one exception. Add a trait at an I/O boundary when a library mock replaces it in a unit test. The mock is the second implementation. The text of SIMPLECODE Rule 4 stays unchanged [Policy].

**Async traits.** Native `async fn` in a trait works with `#[cfg_attr(test, mockall::automock)]`. `.returning` takes the plain value [Trial T5].

- The `async_fn_in_trait` lint and its `#[expect]` are in Concurrency and Async. The lint is an error under `-D warnings` [Trial T5]. The variable `CARGO_BUILD_WARNINGS=deny` fails any clippy warning [Trial T7].
- A signature `-> impl Future<Output = ..> + Send` also mocks. `.returning` must return `Box::pin(async { .. })`. A bare `async {}` fails with E0308 [Trial T5].
- A crate under the coverage gate does not use the `async-trait` crate. See Coverage [Trial T1].
- Outside the gate, put `#[automock]` before `#[async_trait]`. The wrong order compiles and fails at the first `.returning` with E0308, because `.returning` then needs `Pin<Box<dyn Future>>` [Trial T5].

**Lifetime limits.** Use elided lifetimes in a mocked method [Trial T5].

- A method with a generic lifetime and a generic type fails with E0261 [Trial T5].
- A method that returns a reference with a generic lifetime fails with "lifetime may not live long enough" [Trial T5].
- These forms pass: a generic method (one `expect_echo::<u8>()` per type), a `&mut Vec<u8>` argument, a `&str` return with `return_const(String)` and a `&mut u32` return with `return_var` [Trial T5].

**Visibility.** A mock from `#[cfg_attr(test, automock)]` is invisible to `tests/`. A `tests/` file that imports it fails with E0432 [Trial T5].

- Do not add a `test-util` feature to expose mocks. Functional and integration tests use real components [Trial T5].
- `#[double]` needs `mockall_double` as a normal dependency. `mockall` is a dev-dependency. With `mockall_double` as a dev-dependency, `cargo build --lib` fails with E0432 [Trial T5].

**Call checks (RS-11).** Write `store.expect_load().with(predicate::eq("name")).times(1).returning(..)` [Trial T23]. A wrong argument fails with `No matching expectation found`, and a missing call fails with `called 0 time(s) which is fewer than expected 1`. Both exit 100 under nextest [Trial T23].

**Time (RS-17, RS-19).** `start_paused = true` needs the tokio `test-util` feature in the dev-dependencies. Declare it even when `tokio-test` already enables it [Trial T5].

**Environment (RS-18).** Pass an environment value as an argument. Nextest runs each test in its own process. The command `cargo test` shares one process, so a value set by one test leaks into the next [Trial T22].

**HTTP clients (RS-20).** Put the HTTP client behind a trait and mock the trait in a unit test. A loopback server is a real local component, so its test is an integration test [Policy].

## Code-complete loop (per file)

Run this loop for each file that you write or change.

1. Write the tests first. Never write code before its tests.
2. Write the full test set for the file.
3. List the branches that the tests cover. Design for 90% line and 90% branch coverage.
4. Write the code for the file.
5. Run each test alone with the single-test command of the language. Repeat until each test passes.
6. Go to the next file.
7. Stop when every file has its full test set and every test passes alone. That state is code complete.

Inside the loop, never run a sweep, a coverage run, or a functional, integration or scaling test.

Run sweeps and gates once per phase, before the push.

The goal is code complete with tests that are designed for 90% line and 90% branch coverage.

In Rust, the list of step 3 also holds each `match` arm and each `?` site (RS-3). Rustc gives them no branch entry [Trial T1]. RS-14 applies to every file in the loop.

**File-scoped checks.** A file-scoped check reads only the files that you changed and measures no coverage. The loop allows these two checks:

- `rustfmt --check <leaf file>` [Trial T16]. It needs a `rustfmt.toml` at the workspace root with `edition = "2024"` and `style_edition = "2024"` [Trial T16].
- `cargo check -p <crate> --tests --locked` [Trial T16].

Rules for the file checks:

- Never pipe the `rustfmt` run. A piped run once showed exit 0 beside a diff [Trial T16].
- Give `rustfmt --check` a leaf file. It also checks the files that the given file declares with `mod` [Trial T16].
- Without the `rustfmt.toml`, a direct `rustfmt` run uses edition 2015. It fails on 2024-only syntax with a parse error and exit 1 [Trial T16]. A parse error and a formatting diff both exit 1. Read the first output line to tell them apart [Trial T16].
- `cargo fmt` reads the edition from `Cargo.toml` and needs no `rustfmt.toml` [Trial T16].
- Clippy is crate-scoped, so it belongs to the sweep [Docs].

Single-test command for a unit test:

```
cargo nextest run -P unit --locked -E 'binary_id(<crate>) & test(=<module>::tests::<name>)'
```

[Trial T14]. The trial ran this form without `--locked`: `-P unit -E 'binary_id(demo) & test(=x::tests::unit_double_works)'` ran 1 test and exited 0 [Trial T14].

- Read `1 test run` in the output. A miss exits 4 [Trial T14].
- Use the full path `<module>::tests::<name>`. The short name matches nothing [Trial T14].
- Pass `-P <category>` or `--ignore-default-filter`, because the default `none()` filter is intersected with `-E` [Trial T14].
- A test in a bin target has the binary id `<crate>::bin/<name>`. The short id `binary_id(<crate>)` exits 94 there. A test in `src/tests.rs` has the path `tests::<name>` [Trial T23].
- A functional, integration or scaling test never runs in this loop. By hand, the binary id of such a test is `<crate>::<category>` and the command takes `-P <category>` [Trial T14].

Fallback command:

```
cargo nextest run -P unit --locked -p <crate> --lib -- --exact <module>::tests::<name>
```

[Trial T14]. Never pass a bare name after `--`. A bare name matches as a substring, so it selects every test whose name contains that text [Trial T14].

Never use `cargo test` for a single test. A miss exits 0 there [Trial T14]. If you must use it, check that the output says `running 1 test` [Trial T14].

## Sweep and gates (plan level)

The plan owns the sweep. Run it once per phase, after the code of the phase is complete and before the push. Run these steps in order:

1. The unit sweep. It runs every unit test with coverage and applies the coverage gate.
2. The validation gate of the project.
3. Every shell test and every secret scan that the project requires.

The sweep never starts a functional, integration or scaling test. Run a functional test by hand on real hardware. Run an integration or scaling test by hand, in its own process.

Fix each finding in the run that finds it. NEVER defer a finding.

Each language standard lists its sweep commands.

**Rust commands.** The environment is `CARGO_BUILD_WARNINGS=deny` [Trial T7], `RUSTUP_AUTO_INSTALL=0` [Trial T8] and `INSTA_UPDATE=no` [Trial T15]. Put `--locked` on every cargo command that builds, checks, tests, documents or installs [Policy]. The tools `cargo fmt` and `cargo semver-checks` have no such option [Trial T23]. On the coverage items, `CARGO_BUILD_WARNINGS=deny` is [Unverified: T1 and T23 ran coverage without it]. Run every sweep command from the workspace root, because `proptest` skips its seeds outside the workspace [Trial T15]. `<date>` is the dated nightly and `<out>` is the report folder. The sections named in each item hold the reasons.

Preparation:

1. `rustup show active-toolchain || rustup toolchain install` [Trial T8]. A prebuilt image carries the `stable` name (see Toolchain).
2. `rustup toolchain install nightly-<date> --profile minimal -c llvm-tools -c miri -c rustfmt -c clippy -c rust-src` [Trial T0]. Toolchain holds the date and bump rules.

Step 1, unit sweep and gate (Coverage, Gate lane, holds the reasons):

3. `cargo llvm-cov clean` [Trial T2]. Never add `--workspace`.
4. `cargo +nightly-<date> llvm-cov nextest --workspace --branch --no-report -P unit --locked` [Trial T1, T23]. It prints `warning: --branch option is unstable` [Trial T1].
5. `cargo +nightly-<date> llvm-cov report --json --summary-only --ignore-filename-regex '<thin entry files>' --output-path <out>/summary.json` and the same command with `--lcov --output-path <out>/lcov.info` [Trial T23]. Fail the sweep if either exits non-zero [Trial T1]. Omit the flag when no file is excluded, because an empty regex exits 1 [Trial T23].
6. `cargo +nightly-<date> llvm-cov report --fail-under-lines 90 --ignore-filename-regex '<thin entry files>'` [Trial T2, T23]. Trial T2 ran it on stable. Trial T1 saw exit 1 on the failing fixture on the nightly [Trial T1].
7. `jq -e '.data[0].totals.branches | (.count == 0) or (.percent >= 90)' <out>/summary.json` [Trial T1, T23].
8. Guard, print and cross-check:
   - `jq -e '.data[0].totals.branches != null' <out>/summary.json` [Trial T23].
   - `rustc +nightly-<date> --version | grep -q -- '-nightly'` [Trial T23].
   - `jq -r '.data[0].totals.branches | "count=\(.count) covered=\(.covered) percent=\(.percent)"' <out>/summary.json` prints count, covered and percent [Trial T23].
   - `awk -F: '/^BRF:/ {s+=$2} END {print s+0}' <out>/lcov.info` gives the lcov branch total. Fail the sweep when it differs from `count` [Trial T23].
9. For each crate with `unsafe`: `cargo +nightly-<date> miri nextest run -P unit --locked -p <crate>` [Trial T23]. The fallback is `cargo +nightly-<date> miri test -p <crate> --lib --bins --locked` [Trial T23]. Never use `cargo miri test -p <crate>` alone, because it also runs the tests in `tests/` [Trial T23].
10. Optional and advisory: `cargo mutants --test-tool=nextest --cargo-arg=--profile=unit --cargo-arg=--locked` [Trial T23]. Exit 2 is advisory. Exit 4 fails the sweep [Trial T15].

Step 2, validation gate:

11. `cargo fmt --all -- --check` [Docs]. Trial T16 ran `cargo fmt --check`.
12. `cargo clippy --workspace --all-targets --locked --keep-going` [Trial T7]. Build System and Tooling holds the exit codes.
13. `cargo nextest list --workspace --message-format json --ignore-default-filter --locked > <out>/list.json`, then the three checks of "Category check" [Trial T3, T23].
14. `cargo test --doc -p <crate> --locked 2>&1 | grep -E '^running [1-9]'` for each crate with `src/lib.rs`. A match fails the sweep [Trial T6].
15. `cargo hack check --rust-version --workspace --all-targets --locked` [Trial T8, T23]. Toolchain holds the download note and the ban on `--ignore-private`.
16. `cargo hack check --feature-powerset --depth 2 --no-dev-deps --workspace --locked` [Unverified: not run (T12)].
17. `cargo doc --workspace --no-deps --locked` [Unverified: T7 ran only `cargo doc -p <crate> --no-deps`]. A broken link exits 101 under `CARGO_BUILD_WARNINGS=deny` [Trial T7].
18. `cargo deny --locked --config deny.toml check` and `cargo machete` [Trial T23].
19. Libraries: `cargo semver-checks` [Unverified: not run (T12)].
20. Firmware: `cargo build --locked --target <triple> -p <fw>`, then `cargo size` from `cargo-binutils` against the size budget file of the project [Unverified: not run (T19)].
21. FFI: `cbindgen --crate <crate> --lang c --output <tmp>/h.h`, then `diff <tmp>/h.h <committed header>` [Trial T23]. Then check the 16 KB alignment of each `.so` [Unverified: needs the NDK (T20)].
22. Release binaries: build twice from two directories, then `sha256sum` both [Trial T22]. Build System and Tooling holds the `RUSTFLAGS` and the path rules.

Step 3:

23. The project secret scan and the project shell tests. These are project files and not Rust commands.

By hand, each in its own process and never in the sweep: `cargo nextest run -P functional --locked`, then `-P integration`, then `-P scaling` [Trial T3].

**Stable escape lane.** If the nightly lane breaks, the sweep fails. The plan owner may use the stable lane only under the rule of Coverage, Stable escape. The lane runs `cargo llvm-cov clean`, then `cargo llvm-cov nextest --workspace --no-report -P unit --locked`, then `cargo llvm-cov report --fail-under-lines 90 --fail-under-regions 90 --ignore-filename-regex '<thin entry files>'` [Trial T2].

After the sweep, the sweep reviewer computes the advisory LCS (RS-1).

## Coverage

**Gate.** The unit sweep fails below 90% line coverage or below 90% branch coverage. The gate checks the two numbers separately.

Measure coverage at the sweep. Never measure it in the code-complete loop.

Only unit tests carry a coverage target. Functional, integration and scaling tests have none.

**Logic Coverage Score.** The target for the Logic Coverage Score (LCS) is at least 85. It is advisory only. A low LCS never fails a run.

```
LCS = 0.50 × branch% + 0.50 × rule score%
```

Each language standard keeps its own rule-score definition. The sweep reviewer computes the rule score and the LCS.

**Writer.** The TDD writer designs its tests for 90% line and 90% branch coverage. It lists each branch that its tests cover. It never runs the gate and never computes the LCS. In Rust the list also holds each `match` arm and each `?` site (RS-3).

### Gate lane (RS-13)

The tool is `cargo llvm-cov` 0.9.1 on the dated nightly [Trial T1]. The lane runs five steps: clean, the unit run with `--branch`, two exports, the line gate and the branch gate. Sweep items 3 to 8 hold the commands.

- `cargo-llvm-cov` has no branch threshold flag. `report --fail-under-branches 90` exits 1 with `invalid option` [Trial T1]. The flags that exist are `--fail-under-functions`, `--fail-under-lines`, `--fail-under-file-lines`, `--fail-under-regions` and the `--fail-uncovered-*` family [Trial T1].
- The line gate is `report --fail-under-lines 90`. The branch gate is the `jq` check of item 7. Read the two exit codes alone and never merge them into one number [Trial T1].
- `--branch` is nightly only. Stable rejects it with exit 101 [Trial T2]. Never write `--branch` in a stable command [Trial T2]. Never set `RUSTC_BOOTSTRAP` to get it on stable [Policy].
- A zero count passes the `jq` gate only through `.count == 0`. A plain `.percent >= 90` exits 1 on a crate without branches [Trial T1]. The sweep prints count, covered and percent [Trial T23]. The sweep fails on `count == 0` for any crate whose source contains `if` or `match`; a zero is valid only in a crate with no conditional logic [Policy]. The `.data[0]` read asserts one summary element — assert `.data | length == 1` before reading it, so a multi-crate workspace cannot hide a second crate's branches [Docs].
- Pass the same `--ignore-filename-regex` to the line gate and to both exports. In a crate with a `tests/functional` target, a thin `main.rs` added 2 uncovered branches (count 10, covered 8) until the regex removed it (count 8, covered 8) [Trial T23].
- The lane fails when `totals.branches` is missing or the toolchain is stable. Stable JSON holds `branches` with count 0, so the `jq` gate passes and measures nothing [Trial T2]. The guard of item 8 catches a missing field [Docs]. The `-nightly` check catches a stable toolchain [Trial T23].
- The JSON report `version` was `3.1.0` and `percent` is a JSON number [Trial T1]. `totals.mcdc` always reads 0 [Trial T1].
- Run both exports. The lcov export died with SIGSEGV while the JSON export exited 0, so a JSON-only run hides the crash [Trial T1]. Fail the sweep when either exits non-zero [Trial T1].
- Compare the JSON `totals.branches.count` with the sum of the lcov `BRF` lines, and fail on a difference. Trial T23 read count 10 and a `BRF` sum of 10 without the regex, and 8 and 8 with it [Trial T23].
- Run plain `cargo llvm-cov clean` when the toolchain changes, never `clean --workspace` [Trial T2]. After a nightly run, `clean --workspace` left nightly binaries. The stable `report` merged them: instantiations 36 against 18, branches 8 with 0 covered against 0 [Trial T2].
- Nightly cargo 1.101 puts test binaries under `target/llvm-cov-target/debug/build/<pkg>/<hash>/out/`. Stable cargo 1.99.1 uses `.../debug/deps/`. The default ignore regexes hide both [Trial T1].

### What rustc counts as a branch

Counted as branches [Trial T1]:

- `if`, `if let`, `while`, `let ... else` and a match guard.
- Both operands of `a || b` and `a && b` inside an `if`. An operand that never ran shows `-`.

Not counted [Trial T1]:

- Plain `match` arms (literal, range and enum), `?`, `.await`, `matches!`, `unwrap_or` and `for`.
- The second operand of `let c = a && b`. This form gives the first operand only.

A reviewer checks the uncounted forms by hand (RS-3).

### The `async-trait` ban

A crate under the coverage gate may not use the `async-trait` crate [Trial T1]. Use native `async fn` in traits for static dispatch.

- With async-trait 0.1.89 and 0.1.92, `report --lcov` exits 1 with SIGSEGV. `report --json` exits 0 with `branches.count` 4 where the true count is 16. Version 0.1.88 gives 16 on both [Trial T1].
- A test-poor run reads 4 of 4 (100%) with 0.1.92 and 10 of 16 (62.5%) with 0.1.88 [Trial T1]. Stable with `RUSTC_BOOTSTRAP=1` gives the same results. The variable stays banned [Trial T1].
- async-trait 0.1.92 hides the body lines of `#[async_trait]` methods from line coverage, on stable and on the nightly. One run read 13 of 13 lines against 27 of 29 with 0.1.88. An untested body then cannot lower the line gate [Trial T2].
- Native `async fn` in a trait shows 16 branches, exits 0 on lcov and shows the body lines [Trial T1].
- A `dyn` async trait uses a sanctioned path: native `async fn` with an explicit boxed future (`-> Pin<Box<dyn Future<Output = T> + Send>>`) or `enum_dispatch`, or a pinned `async-trait` 0.1.88 as a documented exception (0.1.89 and 0.1.92 corrupt coverage). `dyn` async traits and other async-trait versions are [Unverified: not run].

### Exclusions

- `coverage(off)` and `no_coverage` are PROHIBITED [Policy]. The sweep greps `src/` for `coverage(off)` and `no_coverage` and fails on a match.
- `tests.rs`, `src/w/w_tests.rs` and any `tests/` directory leave the report by default [Trial T4]. Only `--no-default-ignore-filename-regex` shows them [Trial T4]. A `*-tests.rs` name is [Unverified: not run].
- An inline `mod tests { ... }` counts in the file total. The same tests gave 85.71% inline against 66.67% in `tests.rs`, a gap of 19.05 points [Trial T4].
- `src/z/test.rs` (singular) counts in the report [Trial T4]. A test file with a name that the default regexes miss is a finding.
- A thin entry file leaves the report with `--ignore-filename-regex 'src/main\.rs'` on the line gate and on both exports [Trial T1, T2, T23]. A thin entry file only calls a function in the library, such as `run()`. Excluding `src/main.rs` moved lines from 94.29% to 100% [Trial T1].
- The sweep report lists each excluded file with a reason. Each ignore-regex entry needs a reason [Policy].

### Stable escape

The nightly lane is the only gate. If it breaks, because of a crash, missing branch data or a failed export, the sweep fails. The plan owner may record "branch unmeasured, line and region gated on stable" in the phase report. The plan owner may do so only after editing the coverage text in `AGENTS.md`. Nobody lowers the gate silently [Policy]. The stable lane of Sweep and gates (plan level) gates line and region at 90 and leaves branches unmeasured [Trial T2]. It computes no branch% and no LCS, like Shell.

### Rule score for the LCS

The rule score is the rules that pass divided by the rules that apply, times 100. Compute it per change, not per module. A rule passes when the change meets its RS statement. Branch% comes from the `jq` read of the gate run (RS-13). The applicable rules are RS-2 to RS-12 and RS-15 to RS-24. RS-1, RS-13 and RS-14 are out. RS-22 to RS-24 apply only to embedded, FFI and Android crates. A rule applies when the change holds the thing that it governs. The examples are a `Drop` type (RS-6), an async test (RS-17) and an HTTP client (RS-20) [Policy].

Rust-only inputs [Policy]:

- Every `match` arm and guard has a test.
- Every `?` and `Err` site has a test for the exact variant.
- No test ends with a lone `is_ok()`.
- Each generic bound has a test.
- Each `unsafe` block runs under Miri [Trial T23].
- Each ignore-regex entry has a reason.

Decision atoms the sweep reviewer scans [Policy]:

- `if`, `if let`, `while`, `let ... else`, match guards, `&&` and `||`.
- `match` arms and `?` sites.
- `Err(..)` returns, `panic!` and `expect(`.
- Numeric, collection and `Option` parameters (boundary candidates).
- Resource and `Drop` types, `unsafe` blocks and generic bounds.

Report block (the sweep reviewer emits this block, with one `RS-n` line per applicable rule):

```
LOGIC COVERAGE REPORT
=====================
Scope:                   <files and functions changed>
Branch coverage:         XX.X%   (tool: cargo-llvm-cov on nightly-<date>, from the RS-13 gate run)
Rule score:              XX.X%   (Y of Z applicable rules covered)

Rule attestation:
  RS-2  No vacuous assertions   COVERED   | <count> assertions, all bound
  RS-3  Per-branch tests        COVERED   | 12 branch atoms, 9 match arms, 4 `?` sites, all covered
  RS-4  Boundary tests          GAP       | parameter `count`: missing `MAX` case
  RS-5  Negative-path tests     COVERED   | 4 `Err` sites, 4 exact-variant tests
  ...

Logic Coverage Score:    XX.X%             (target: at least 85, advisory)
Gaps to close (if any):
  - RS-4 boundary at <file>:<line> for parameter `count` (`MAX` case)
  - ...
```

### Numbers change with each toolchain

The toolchain floats on stable and the nightly date moves. Every coverage number can change with a toolchain. Re-baseline after each change and fix any new finding in the same run.

- Rust 1.100.0 changes coverage output and the build-directory layout [Docs]. See Toolchain for trial T9.
- Branch coverage has no stabilization plan, and MC/DC is removed [Docs].

## Platform Testing

The host owns the gates. A device or simulator run is a functional test and carries no coverage target. Run it by hand. The sweep never starts it.

**Host-first embedded (RS-22).** Split firmware into logic library crates and one thin firmware binary. Test the library crates on the host in unit tests [Unverified: not run (T19), needs hardware].

- Replace each hardware boundary in a host unit test with `embedded-hal-mock`, and end each expectation list with `done()` [Unverified: not run]. The crate is a library double that never touches hardware. It is not `no_std`, so it belongs in `dev-dependencies` [Docs].
- A device test uses `embedded-test` with `probe-rs run --chip <chip>`. It is a functional test and uses no mock [Unverified: needs hardware (T21)]. A functional test fails when its probe is missing.
- The crate `embedded-test` needs `[[test]] name = "functional" harness = false`. Check 3 allows that one entry in a firmware crate. Record it in the firmware README [Unverified: needs hardware (T21)].
- The runner must exit non-zero when no board is attached. The exit status of `probe-rs run` with no probe is not known [Unverified: needs hardware (T21)].
- QEMU and Renode are separate simulator tools, so a run of the real ELF on them is functional [Unverified: not run (T19)].

**FFI test mapping (RS-23).** Test the Rust side of each seam in a unit test. Run Miri on the seam (sweep item 9). Check header drift in the sweep (sweep item 21) [Trial T23]. The seam tests are [Unverified: not run (T20)].

- `catch_unwind` in the boundary helper returns -1 under unwind and does nothing under abort [Trial T10].
- A unit test of the helper passes under unwind while the shipped binary aborts under `panic = "abort"`. Test a `panic = "abort"` crate with an integration test of the built binary on the host. When the binary runs on the device, use a functional test instead. Each test triggers a panic and checks exit 134 [Trial T10].

**Android functional runs (RS-24).** Run device tests by hand with `cargo ndk-test` or `atest` [Unverified: needs the NDK and a device].

- The runner must exit non-zero when no device is attached [Unverified: needs the NDK and a device].

## Enforcement and Summary

The section Sweep and gates (plan level) holds the enforcement steps. The project pipeline runs the unit sweep and the validation gate on every push and merge request.

**The sweep enforces** (a finding fails the run):

- 90% line and 90% branch on the unit run, with both exports exiting 0 (RS-13, sweep items 3 to 8).
- The category check: JSON, count and layout (RS-15, RS-16, sweep item 13).
- The doctest audit (RS-21, sweep item 14).
- Formatting, clippy and the MSRV check (sweep items 11, 12 and 15).
- Miri on each crate with `unsafe` (RS-7, sweep item 9).
- The scheduled Kani lane on pure leaf logic (Formal verification) — a missing lane is a finding.
- Every other sweep item that applies to the project kind (items 16 to 22).

**The review enforces** (the reviewer reads the change):

- The advisory LCS and the report block (RS-1).
- No vacuous assertion, a test for each arm and each `?` site, and an exact variant for each `Err` (RS-2, RS-3, RS-5).
- Boundaries, resource tests, single-act tests, names and decision tables (RS-4, RS-6, RS-8, RS-9, RS-12).
- Mocks at boundaries only, with exact matchers (RS-10, RS-11, RS-17 to RS-20).
- A macro-made test outside the allowed forms (`rstest`, `proptest!`, `#[test_case]`), a `cfg` gate that is true during the sweep and a bare `return` in a test (RS-16).
- A zero branch count in a crate with conditional logic, and every excluded file with its reason.
- A hyphen inside a lint key, a `Box::leak` and a `let _ =` on a `Result`.

**The writer enforces** (the writer never runs the sweep):

- Tests before code, and the full test set for each file (RS-14).
- A list of each branch, `match` arm and `?` that the tests cover.
- Only the single-test command and the file-scoped checks.
- A stop and a question before any of these:
  - A new `unsafe` block.
  - A new crate.
  - A change of the panic strategy.
  - A task that seems to need an `#[ignore]` or a `cfg` gate on a test. RS-16 bans both, so the caller changes the task.
  - N above 4 in a decision table.

## References

- Rust API Guidelines (rule IDs with the prefix `API`), ANSSI Secure Rust Guidelines (prefix `ANSSI`), Microsoft Pragmatic Rust Guidelines (prefix `MS`), RustSec advisories (prefix `RUSTSEC`) and RFC 430.
- The Rust Style Guide, and the primary documentation of Cargo, Clippy, rustfmt, rustdoc, cargo-nextest, cargo-llvm-cov and the other tools named here (the `[Docs]` tags).
- `CODINGSTANDARDS-C.md` (C-1 to C-19) and `CODINGSTANDARDS-PYTHON.md` (T-1 to T-18) hold the matching test rules for those languages.
- **Related standards.** `CODINGSTANDARDS-SIMPLECODE.md` and `CODINGSTANDARDS-SIMPLELANG.md` apply in addition to this document.

---

**Document Status:** Active
**Last Updated:** November 5, 2026
**Applies To:** New and modified first-party Rust source (edition 2024): command-line tools, libraries, async services, embedded `no_std` firmware, and Android or other FFI code. Vendored crates and generated code are exempt.
**Authority:** Rust API Guidelines, ANSSI Secure Rust Guidelines, Microsoft Pragmatic Rust Guidelines, RustSec advisories, the primary tool documentation, and the trial runs of 2026-11-05. The trials used stable Rust 1.99.1 and `nightly-2026-11-05`.
