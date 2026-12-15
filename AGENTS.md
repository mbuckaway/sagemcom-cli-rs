# AGENTS.md — sagemcom-cli-rs

Guidance for agents and contributors. Read `docs/` (the plan-create doc set) and the vendored
`CODINGSTANDARDS-*.md` before writing code.

## Read first

1. `docs/ARCHITECTURE.md`, `docs/DESIGN.md`, `docs/PROJECTPLAN.md`, and the configuration contract
   in `crates/sagemcom-config/src/{schema,template,validate}.rs`.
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

## Configuration

- One file: `$XDG_CONFIG_HOME/sagemcom/config.toml`, else `~/.config/sagemcom/config.toml`.
  `cli.toml`, `daemon.toml` and `.env` are gone, and no environment variable sets a setting.
  `modem.host`, `modem.user` and `modem.password` have no defaults.
- `sagemcom config set <key> <value>` is the only durable way a setting changes; `--config` selects
  the file. Only `--host`, `--user`, `--password`, `--output` and `--color` override a setting, and
  only for one run; they never write the file.
- Default CLI output is human (`output.format = "human"` in `sagemcom-config`); the twelve default
  colors live in `sagemcom_config::schema::ColorsConfig`, and the global `--color <auto|always|never>`
  overrides `[output] color`. No environment variable sets output format or color. Tests that assert
  JSON output must pass `-o json` (or set `output.format = "json"` in the temporary config); `batch`
  keeps JSON as its default.
- Tests build a temporary configuration with `sagemcom_config::template::render` and
  `sagemcom_config::save::write_atomic` (mode 0600), then pass `--config`. Never read or write a
  developer or operator configuration file, and never rely on an environment variable for a setting.
- A missing file, a loose mode, an unknown key, a newer `schema_version` or an empty required key
  makes the daemon and every command that reaches the modem exit 8 with the fix named. Assert the
  code.
- The daemon never writes the file. It loads it at startup and again on `POST /v1/reload`;
  `GET /v1/config` is redacted.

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
