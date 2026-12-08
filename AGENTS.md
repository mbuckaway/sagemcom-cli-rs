# AGENTS.md — sagemcom-cli-rs

Guidance for agents and contributors. Read `docs/` (the plan-create doc set) and the vendored
`CODINGSTANDARDS-*.md` before writing code.

## Read first

1. `docs/ARCHITECTURE.md`, `docs/DESIGN.md`, `docs/PROJECTPLAN.md`.
2. `${HOME}/.agents/rules/global-hard-rules.md`, `read-patterns.md`, `prefer-library-code.md`,
   `coding-guidelines.md`, `git.md`.
3. Vendored `CODINGSTANDARDS-RUST.md` (RS-1…RS-24), `CODINGSTANDARDS-SIMPLECODE.md`,
   `CODINGSTANDARDS-SIMPLELANG.md`.
4. `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

## Hard rule — never reboot the modem

**No agent may issue a live reboot** of the modem — not `client.reboot()`, not the daemon's
`POST /v1/reboot`, not `sagemcom system reboot`. Live reboots are **operator-only**. Agent-run tests
must mock the reboot; the operator runs the live reboot acceptance test. The daemon, once the user
starts it, is the only thing that may reboot automatically (per its config).

## Standards

- Rust edition 2024, `resolver = "3"`, virtual-root workspace with members in `crates/*`.
- `#![forbid(unsafe_code)]` at each logic crate root; no `unwrap`/`expect`/panic in production.
- TDD: tests first, Red→Green→Refactor; `cargo nextest`; coverage ≥ 90% line and branch.
- `print_stdout`/`print_stderr` are allowed only in `main.rs` and the renderer; use
  `#[expect(..., reason)]` where the lint fires.
- `cargo nextest run -P functional` (`kind(test)`) is the local release gate that proves the CLI
  parity rows.
- The only coverage exclusion is `src/main\.rs$`.

## Branch and PR policy

- Never commit to `main` — PR-only. Work on `topic/<name>` branches; one PR per epic; squash-merge;
  delete the branch after merge. Conventional Commits (scope = crate). No AI advertising.
