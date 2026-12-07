# Oracle pins (frozen behavior oracles)

The two Python projects are the behavior oracles; they are pinned to exact refs so every parity
citation is immutable. Both are MIT-licensed.

The full oracle trees are cloned locally into `vendor/` and **git-ignored** — the trees (especially
saltrouter-cli's 368 KB `data/gui_xpaths.json`, derived from Sagemcom proprietary firmware) are not
committed; the pinned commit SHA is the immutability guarantee, and the small MIT test fixtures are
committed under `fixtures/python-sagemcom-api/`.

## Pin table

| Oracle | URL | Ref | Pinned commit | License | Captured |
|---|---|---|---|---|---|
| python-sagemcom-api | https://github.com/iMicknl/python-sagemcom-api | tag `v1.6.0` | `3759c4c7c9d17a7d104587655f59173128aa16d1` | MIT (© 2021 Mick Vleeshouwer) | 2026-12-05 |
| saltrouter-cli | https://github.com/Flurin17/saltrouter-cli | commit on `main` (no tags) | `2a1303c0e5c1b9fd779a87623be5ab954aae6255` | MIT (© 2026 Flurin) | 2026-12-05 |

## Re-fetch / drift procedure

```sh
git -C vendor/python-sagemcom-api fetch --tags
git -C vendor/python-sagemcom-api checkout 3759c4c7c9d17a7d104587655f59173128aa16d1
git -C vendor/saltrouter-cli fetch
git -C vendor/saltrouter-cli checkout 2a1303c0e5c1b9fd779a87623be5ab954aae6255
```

A changed pin is a `PARITY.md` re-baseline, never a silent bump.

## Frozen fixtures (committed)

`fixtures/python-sagemcom-api/` (copied from `tests/fixtures/`, MIT test data): `login_success`,
`login_auth_error`, `login_invalid_session`, `login_retry_error`, `xpath_value`, `xpath_invalid_path`,
`xpath_unknown_path_error`, `xpaths_mixed_errors`, `device_info`, `device_info_fallback_partial`,
`hosts`.

## Fixture-capture procedure

### Agent-safe (non-disruptive; credentials only)
- `logIn` (SHA512) → `getValue` on a non-secret XPath → the `wan` WAN-status reply.
- `--dry-run` `reboot` transcript (action shape only; sends nothing).

### Operator-only (disruptive — the agent must NEVER execute)
- **Live reboot acceptance test**: pre-state (`get_device_info` uptime/`reboot_count` +
  `get_wan_status`) → the **operator** issues `reboot()` → poll `TcpStream::connect` + `login()` until
  the modem returns (~5 min) → assert `reboot_count` incremented / uptime reset, WAN up, and an
  internet probe succeeds → record the transcript. The operator also exercises the daemon's
  `POST /v1/reboot` once.
- **Operator wrapper**: `scripts/operator/reboot-acceptance.sh` implements that pre/post sequence.
  Agents may run only `--help` and `--dry-run` (both invoke no client); the live mode requires
  `--i-am-the-operator` and refuses `AGENT=1` or `CI=1`. No agent runs the live mode.

### Secret hygiene
No real-credential `auth-key`/`pass_hash` in fixtures/transcripts; use a rotated/test password; choose
a non-secret `getValue` target; redact every captured value.
