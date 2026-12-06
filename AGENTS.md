# AGENTS.md — sagemcom-cli-rs

Guidance for agents and contributors. Read `docs/` (the plan-create doc set) and the vendored
`CODINGSTANDARDS-*.md` before writing code.

## Read first

1. `docs/ARCHITECTURE.md`, `docs/DESIGN.md`, `docs/PROJECTPLAN.md` (once generated).
2. `${HOME}/.agents/rules/global-hard-rules.md`, `read-patterns.md`, `prefer-library-code.md`,
   `coding-guidelines.md`, `git.md`.
3. Vendored `CODINGSTANDARDS-RUST.md` (RS-1…RS-24), `CODINGSTANDARDS-SIMPLECODE.md`,
   `CODINGSTANDARDS-SIMPLELANG.md`.
4. `${HOME}/.agents/runbooks/porting-python-to-rust.md`.

## Standards

- Rust edition 2024, `resolver = "3"`, virtual-root workspace with members in `crates/*`.
- `#![forbid(unsafe_code)]` at each logic crate root; no `unwrap`/`expect`/panic in production.
- TDD: tests first, Red→Green→Refactor; `cargo nextest`; coverage ≥ 90% line and branch.

## Branch and PR policy

- Never commit to `main` — PR-only. Work on `topic/<name>` branches; one PR per epic; squash-merge;
  delete the branch after merge. Conventional Commits (scope = crate). No AI advertising.
