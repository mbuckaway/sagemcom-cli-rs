# Probe 01 — edition-2024 workspace and MSRV

| Field | Value |
|---|---|
| Task | RT01 |
| Status | `PASS` |
| Date | 2026-12-06 |
| Host | `Darwin 27.3.0 arm64` |
| Decision unblocked | `RE0.P1` workspace bootstrap, trace `RFR-0` |
| MSRV | 1.88 accepted |
| Blocking | none |

This probe proves that a virtual workspace with three crates builds, formats and lints on stable
Rust with edition 2024, `resolver = "3"` and `rust-version = "1.88"`. It also proves that the 1.88
toolchain accepts the same workspace. The result unblocks the real workspace in RT08.

## 1 Red step — command and expected-exit table

This table was written before any command ran. Each expected exit code is the pass condition.

| # | Command (run inside the throwaway workspace) | Expected exit |
|---|---|---|
| 1 | `rustc -V` | 0 |
| 2 | `cargo -V` | 0 |
| 3 | `cargo build` | 0 |
| 4 | `cargo fmt --all --check` | 0 |
| 5 | `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| 6 | `cargo hack check --rust-version --workspace --all-targets` | 0 |

## 2 Fixture — throwaway virtual workspace

The probe created a virtual workspace at `/tmp/re0-rt01-toolchain` with exactly three member crates,
`a`, `b` and `c`. Each crate has a manifest and a library with `#![forbid(unsafe_code)]`.

The root manifest:

```toml
[workspace]
resolver = "3"
members = ["a", "b", "c"]

[workspace.package]
edition = "2024"
rust-version = "1.88"
```

Each member manifest uses workspace inheritance:

```toml
[package]
name = "a"
version = "0.0.0"
edition.workspace = true
rust-version.workspace = true
```

Each library file:

```rust
#![forbid(unsafe_code)]
```

`cargo metadata --format-version 1 --no-deps` listed the packages `a`, `b` and `c` and three
workspace members. The command exited 0.

## 3 Observations (literal output)

The shell ran every command in `/tmp/re0-rt01-toolchain`. macOS reports the tree as
`/private/tmp/re0-rt01-toolchain` in cargo output. The text below is copied as printed.

### 3.1 `rustc -V`

```console
rustc 1.100.1 (20ddd0171 2026-11-25)
```

Exit code: 0.

### 3.2 `cargo -V`

```console
cargo 1.100.1 (3acc79c0c 2026-11-05)
```

Exit code: 0.

### 3.3 `cargo build`

```console
   Compiling c v0.0.0 (/private/tmp/re0-rt01-toolchain/c)
   Compiling a v0.0.0 (/private/tmp/re0-rt01-toolchain/a)
   Compiling b v0.0.0 (/private/tmp/re0-rt01-toolchain/b)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.30s
```

Exit code: 0.

### 3.4 `cargo fmt --all --check`

```console
```

The command printed no diff. Exit code: 0. No formatting change was needed, so `cargo fmt --all`
was not run.

### 3.5 `cargo clippy --workspace --all-targets -- -D warnings`

```console
    Checking c v0.0.0 (/private/tmp/re0-rt01-toolchain/c)
    Checking b v0.0.0 (/private/tmp/re0-rt01-toolchain/b)
    Checking a v0.0.0 (/private/tmp/re0-rt01-toolchain/a)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.19s
```

Exit code: 0. No warning and no lint failed.

### 3.6 `cargo hack check --rust-version --workspace --all-targets`

First run:

```console
info: running `rustup run 1.88 cargo check --all-targets` on a (1/3)
    Checking a v0.0.0 (/private/tmp/re0-rt01-toolchain/a)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.35s

info: running `rustup run 1.88 cargo check --all-targets` on b (2/3)
    Checking b v0.0.0 (/private/tmp/re0-rt01-toolchain/b)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.02s

info: running `rustup run 1.88 cargo check --all-targets` on c (3/3)
    Checking c v0.0.0 (/private/tmp/re0-rt01-toolchain/c)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.02s
```

Exit code: 0.

Validation run, a second execution of the same command:

```console
info: running `rustup run 1.88 cargo check --all-targets` on a (1/3)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.00s

info: running `rustup run 1.88 cargo check --all-targets` on b (2/3)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.00s

info: running `rustup run 1.88 cargo check --all-targets` on c (3/3)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.00s
```

Exit code: 0. The validation run matches the first run.

Supplementary evidence, `rustc +1.88 -V`:

```console
rustc 1.88.0 (6b00bc388 2025-06-23)
```

Exit code: 0.

## 4 MSRV result

MSRV 1.88 is accepted. `cargo hack` checked all three crates with rustup toolchain 1.88 on both
runs, and each run exited 0.

Scope limit: the probe crates have no dependencies. A real dependency can raise the floor. RT08 and
later tasks re-run `cargo hack check --rust-version` after they add a dependency.

## 5 Decision and blocking

- **Decision unblocked:** `RE0.P1` workspace bootstrap, trace `RFR-0`. Edition 2024, `resolver =
  "3"` and `rust-version = "1.88"` work on stable rustc 1.100.1 and on MSRV rustc 1.88.0.
- **Blocking:** none.
- **MSRV:** 1.88 accepted.

## 6 Cleanup

The probe deleted the throwaway tree:

```console
$ rm -rf /tmp/re0-rt01-toolchain
```

A check with `test -e /tmp/re0-rt01-toolchain` printed `ABSENT`. The tree is gone.

`git status --porcelain` in the repository:

```console
 M docs/spikes/00-index.md
?? docs/spikes/01-toolchain.md
```

The working tree holds only the two RE0.P0 documents above. The throwaway tree left no path in the
repository.
