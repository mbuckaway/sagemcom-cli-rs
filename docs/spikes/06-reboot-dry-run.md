# Probe 06 — reboot dry-run shape

| Field | Value |
|---|---|
| Task | RT06 |
| Status | `PASS` |
| Date | 2026-12-06 |
| Host | `Darwin 27.3.0 arm64` |
| Pinned oracle | `vendor/saltrouter-cli` @ `2a1303c0e5c1b9fd779a87623be5ab954aae6255` |
| Oracle version | `saltrouter-cli 0.1.0` |
| Python | 3.15.2 (`click 8.5.1`, `httpx 0.29.0`) |
| Decision unblocked | `RFR-7`, parity row `reboot` — shape only, row stays `unverified` |
| Blocking | none |

This probe captures the exact dry-run envelope that the pinned CLI oracle emits for a reboot and
proves the capture sends nothing. It is a shape-only, send-nothing probe: no modem is contacted, no
client or transport is constructed, and no socket is opened. A live reboot remains operator-only
(`AGENTS.md`; the epic non-goals: "no reboot code path at all").

## 1 Red step — expected shape (written before running)

The expected stdout is one compact JSON object followed by exactly one newline (single LF, no CR):

```json
{"dry_run":true,"actions":[{"method":"reboot","xpath":"Device","parameters":{"source":"GUI"}}]}
```

- Total length: 96 bytes including the trailing newline.
- Top-level keys: exactly `dry_run` (boolean `true`) and `actions` (array of one object).
- The single action has exactly the keys `method`, `xpath` and `parameters`; there is **no `id`**.
  Ids are assigned at send time, not at construction (`client.py:88-96`, `client.py:203`).
- `parameters` has exactly one key, `source`, with value `GUI`.

The expected pass condition is exit code 0, empty stderr, and the bytes above. Because `--host` is
set to the non-routable TEST-NET-1 address `192.0.2.1`, any accidental connection attempt would fail
or hang instead of reaching a device.

## 2 Commands

The pinned CLI installs the console entry point `saltrouter` (not `saltrouter-cli`;
`saltrouter = "saltrouter_cli:main"` in `pyproject.toml`). `--help` confirms the two write paths:

- `saltrouter system reboot [--dry-run] [-y/--yes]`
- `saltrouter rpc XPATH METHOD [PARAMS]... [--dry-run] [-y/--yes]`

The global `--host` must precede the subcommand. Placed after it, Click rejects it with exit 2
(`Error: No such option '--host'`); before it, the group consumes it. The exact commands run were:

```sh
saltrouter --host 192.0.2.1 system reboot --dry-run
saltrouter --host 192.0.2.1 rpc Device reboot --dry-run
```

`--yes` is not required for the dry run: `run_write` returns on `dry_run` before the `yes is False`
confirmation check (`cli.py:131-133` precede `cli.py:134-140`).

## 3 Observations (literal)

### 3.1 `system reboot --dry-run`

```console
$ saltrouter --host 192.0.2.1 system reboot --dry-run
{"dry_run":true,"actions":[{"method":"reboot","xpath":"Device","parameters":{"source":"GUI"}}]}
```

- Exit code: 0.
- stdout: 96 bytes, `od -c` ends `}  \n` (single newline, no carriage return).
- stderr: 0 bytes.
- Wall time: 0.1719 s (dominated by Python interpreter start-up).

### 3.2 `rpc Device reboot --dry-run`

```console
$ saltrouter --host 192.0.2.1 rpc Device reboot --dry-run
{"dry_run":true,"actions":[{"method":"reboot","xpath":"Device","parameters":{"source":"GUI"}}]}
```

- Exit code: 0.
- stdout: 96 bytes, identical bytes to §3.1.
- stderr: 0 bytes.
- Wall time: 0.1728 s.

### 3.3 Equality

`cmp` reported the two stdout captures IDENTICAL, and IDENTICAL to the run under the socket-audit
wrapper (§5.3). The two CLI paths build the same action: `system_reboot` calls
`action("reboot", "Device", {"source": "GUI"})` (`cli.py:1625`), and `rpc_cmd` calls
`action(method, xpath, {"source": "GUI"} if method == "reboot" else p)` (`cli.py:435`), which for
`rpc Device reboot` is the same dict.

## 4 Confirmed action fields

The stdout was parsed back from the raw bytes:

| Check | Observed |
|---|---|
| Top-level keys | exactly `actions`, `dry_run` |
| `dry_run` | `true` (JSON boolean) |
| `actions` length | 1 |
| Action keys | exactly `method`, `parameters`, `xpath` |
| `method` | `reboot` |
| `xpath` | `Device` |
| `parameters` keys | exactly `source` |
| `parameters.source` | `GUI` |
| `id` present in the action | **no** |
| Exact byte match to §1 | yes (96 bytes) |

The absence of `id` is by design. `action()` builds only `method`/`xpath`/`parameters`
(`client.py:88-96`, docstring: "id is assigned when the request is sent"). The id is added later, at
send, by `[dict(a, id=i) for i, a in enumerate(actions)]` (`client.py:203`). A dry run never reaches
that line, so the action has no `id`.

## 5 Proof that nothing was sent

### 5.1 Code path

The `--dry-run` flag is declared once for every write command by `write_options` (`cli.py:96-97`). It
reaches `run_write` (`cli.py:129`), whose first statement is the dry-run branch:

```text
cli.py:131    if dry_run:
cli.py:132        out({"dry_run": True, "actions": actions})
cli.py:133        return
...
cli.py:141    results = client().request(actions)
```

The function returns at line 133. The only call to `client()` in this path is line 141, which
constructs the `XmoClient` (and therefore an `httpx` transport) only after the early return. Both
callers hand the flag straight through:

- `system_reboot` (`cli.py:1619-1625`) calls `run_write([...], dry_run, ...)`.
- `rpc_cmd` (`cli.py:416-439`) calls `run_write([...], dry_run, ...)`.

No other line on either path constructs a client or transport. Therefore the dry run cannot open a
connection.

### 5.2 Instant exit

Both invocations exited 0 in about 0.17 s, well under the CLI's 30.0 s HTTP timeout
(`--timeout [default: 30.0]`). A process that exited before any timeout could not have waited on a
socket. This is corroborating evidence, not the primary witness.

### 5.3 No socket opened — direct witness

A Python audit hook (`sys.addaudithook`) was installed before the package was imported, recording
`socket.__new__`, `socket.connect`, `socket.getaddrinfo`, `socket.gethostbyname`, `socket.bind` and
`socket.sendto`. This covers the Python `socket` layer that `httpx`/`httpcore` uses.

Positive control (same hook, a deliberately created local UDP socket):

```console
socket.__new__	(<socket.socket fd=-1, family=0, type=0, proto=0>, 2, 2, 0)
```

The hook demonstrably fires. Then the literal `saltrouter` console script was run twice with the hook
installed at interpreter start-up (`sitecustomize.py`), and with a fresh log per run:

| Run | Exit | stderr | Socket audit log |
|---|---|---|---|
| `saltrouter --host 192.0.2.1 system reboot --dry-run` | 0 | 0 bytes | EMPTY — no event |
| `saltrouter --host 192.0.2.1 rpc Device reboot --dry-run` | 0 | 0 bytes | EMPTY — no event |

The same commands were also run through a wrapper that installs the hook and calls
`saltrouter_cli.main()` directly; both produced the identical 96-byte stdout, exit 0, and an empty
audit log. No socket was constructed, bound, resolved, connected or used to send.

The direct witness is the audit hook (the transport uses the Python `socket` module, and a positive
control proves detection). The code path (§5.1) and the instant exit (§5.2) corroborate it. Together
they show the capture sent nothing.

## 6 Decision and blocking

- **Decision unblocked:** `RFR-7`, parity row `reboot`, shape only. The dry-run envelope is
  `{"dry_run":true,"actions":[{"method":"reboot","xpath":"Device","parameters":{"source":"GUI"}}]}`
  plus one newline, with no `id` on the action. Ids are assigned at send (`client.py:203`).
- **Parity row status:** `reboot` stays **`unverified`**. This probe captures only the request shape.
  It does not perform a reboot, so the row cannot move to `match`; a live reboot is operator-only.
- **Blocking:** none. The dry-run path does not touch the network.

## 7 Cleanup

All probe artifacts lived outside the repository: the venv at `/tmp/re0-rt06-venv`, the audit
wrapper, `sitecustomize` hook and captured outputs under `/tmp`. They were deleted after the probe;
no throwaway tree left a path in the repository. `docs/spikes/00-index.md` was not edited by this
probe.

Repository status after the probe is recorded in the task report.
