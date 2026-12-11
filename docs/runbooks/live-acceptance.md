# Runbook — live reboot acceptance test (OPERATOR ONLY)

**Status:** specification, and a **hard prohibition on agents**. No agent — main session or
subagent — may execute any part of this runbook that issues a reboot: not `client.reboot()`, not
`sagemcom system reboot`, not `sagemcom daemon reboot`, not `POST /v1/reboot`. An agent may read this
file, prepare commands, and review a transcript. That is all.

**Decides:** whether the release candidate is allowed to be tagged. It is the only test that proves
the modem accepts a reboot and recovers.

**Applies to:** the repo owner/operator, on the machine with the live modem, once per release
candidate. **Trigger:** run it only when every epic is complete and the operator is onsite at the
modem; until then reboot testing is deferred and no agent runs any part of it.

**Companions:** `docs/runbooks/release.md` (the release procedure), `docs/CI-AND-RELEASE.md` §8 (the
gate this test arms), `docs/PARITY.md` §5.5 (the cutover row),
`scripts/operator/reboot-acceptance.sh` (the operator wrapper for §3–§6),
`docs/PINS.md:42-47`, `AGENTS.md`.

---

## 0. Why this is not in CI

The repo's tests prove the request shape and the response parsing with a mock client:
`-P unit: api_reboot_action`, `-P unit: api_reboot_connector_only`,
`-P unit: api_reboot_post_send_io_not_resent`. The CLI's three reboot tests
(`-P functional: test_cli_system_reboot_with_yes_sends_one_reboot_action`,
`test_cli_system_reboot_without_yes_exits_six_and_sends_nothing`, and
`test_cli_system_reboot_dry_run_matches_rt06_bytes_and_sends_nothing`) run against the loopback fake
modem; the daemon's `control_reboot_requires_confirm` exists from RE12 and uses a mock client, never
a live modem. None of the current in-gate tests opens a connection to the real modem. The `--dry-run`
capture proves the action shape only; it sends nothing.

This test drops the link. It cannot run in CI, it cannot be automated, and it cannot be delegated.
The release workflow cannot run it either; it only checks that the operator recorded it
(`LIVE_ACCEPTANCE_SHA`).

---

## The rules, up front

1. **Operator only.** If you are an agent, stop. Do not run any command below that reboots or that
   starts the daemon — including the §1 pre-flight, which talks to the live modem. An agent may print
   the commands; the operator runs them.
2. **Wait for the trigger.** Every epic must be complete and the operator must be onsite at the
   modem. Reboot testing is deferred until then; a partly-finished port is not a candidate.
3. **Run it once per release candidate**, on the exact commit that will be tagged, **after** the
   version-bump PR merges and **before** the tag. No merges between this test and the tag.
4. **Use a test/rotated password and a non-secret read target.** Never commit a real `auth-key`,
   `pass_hash`, session id, nonce or cookie (`PARITY.md` §5.7).
5. **Do not retry the reboot request.** The connection drops by design. A retry can reboot twice; the
   library's `ConnectorOnly` policy exists precisely to not resend after the request was sent.
6. **Have physical access.** If the modem does not come back within ~5 minutes, the recovery is a
   power-cycle by hand. Do not run this while you are remote from the device.
7. **Record the result or the release is blocked.** There is no "probably fine".

---

## 1. Preconditions

- [ ] The candidate SHA is `origin/main` HEAD, the gate is green on it, and no PR is about to merge.
- [ ] The candidate binaries are built from that SHA (`cargo build --release --locked`) — not from a
      stale `target/` and not from an earlier artifact.
- [ ] `SAGEMCOM_PASSWORD` (or `SAGEMCOM_PW`) is available in the environment or `.env` (0600); the
      secret is not on a command line.
- [ ] `~/.config/sagemcom/cli.toml` (and `daemon.toml` for the daemon leg) names the right
      `modem.host`, `modem.user`, `modem.port`.
- [ ] The modem answers a normal login and a normal read **before** you start. On macOS 15+, grant
      **Local Network** access to the app that runs the binary (System Settings → Privacy & Security →
      Local Network). Without it, an Apple-signed `curl` can reach the router while the built binary
      fails with `EHOSTUNREACH` (`connection failed`); the permission is per app, not per network.
- [ ] The read paths match the firmware. A Sagemcom F@st 5689 (firmware 2.14.1) has no
      `Device/DeviceInfo/SerialNumber` leaf and resolves the WAN alias as
      `Device/IP/Interfaces/Interface[Alias="IP_DATA"]` — the predicate is `[Alias="…"]`, not
      `[@Alias='…']`. Use `Device/DeviceInfo/ModelName` for the non-secret read and override
      `--xpath`/`--wan-xpath` on `scripts/capture/live-read.sh` for other firmware.
- [ ] A ~15 minute window in which a dropped link is acceptable; nobody is on a call or a backup.
- [ ] You know the previous reboot count and uptime; you will compare, not guess.
- [ ] You have the release ticket open for the transcript.

A quick pre-flight (no reboot). The operator runs this; an agent may print the commands but must not
execute them, because they open a session against the live modem:

```sh
sagemcom login
sagemcom info -o json | jq '{RebootCount, UpTime}'
sagemcom wan -o json | jq '.status'
curl -fsS -o /dev/null -w '%{http_code}\n' https://www.google.com/generate_204
```

If the pre-flight fails, stop. You are not testing the reboot path; you are debugging the network.

`scripts/operator/reboot-acceptance.sh --dry-run` prints the exact pre-state, reboot and post-state
plan and invokes no client; `--help` prints its modes. Both exit 0 and are the only agent-safe modes.
The live mode requires `--i-am-the-operator` and refuses `AGENT=1` or `CI=1`; it runs §3–§6 and
never accepts or prints a password. The runbook remains the authority; the script implements it.

---

## 2. Freeze the candidate

```sh
git fetch origin main
git switch --detach origin/main
SHA=$(git rev-parse HEAD)
cargo build --release --locked
./target/release/sagemcom --version
```

Record `SHA` in the transcript. The release guard will compare `LIVE_ACCEPTANCE_SHA` to the tag's
commit, so a test on any other commit is worthless.

---

## 3. Pre-state

Write the pre-state to a scratch directory (never into the repo if it contains anything redacted-only):

```sh
OUT=$(mktemp -d)
TZ=UTC date -u +%Y-%m-%dT%H:%M:%SZ | tee "$OUT/pre-time.txt"
./target/release/sagemcom info -o json  > "$OUT/pre-info.json"
./target/release/sagemcom wan  -o json  > "$OUT/pre-wan.json"
jq '{RebootCount, UpTime}' "$OUT/pre-info.json"
jq '.status' "$OUT/pre-wan.json"
```

Record the numbers verbatim. `RebootCount` incrementing is the primary assertion; a reset
`UpTime` is the fallback when the firmware does not expose a usable counter.

---

## 4. Reboot — the operator action (never an agent)

Issue **one** reboot through the product path:

```sh
./target/release/sagemcom system reboot --yes
```

The POST's connection drops. **Do not retry it.** Do not run `--dry-run` here; that proves the shape,
not the hardware, and it is a different test.

If the CLI returns a transport error *after* the request was sent, treat the reboot as issued and go
to the poll step. If it fails *before* the request was sent (connection refused to the modem), the
reboot did not happen; fix the connection and start again from §3.

---

## 5. Poll until the modem returns

Bound the wait at ~5 minutes (300 s). Poll with a real login, not a TCP connect alone — a listening
port proves the web server is up, not that auth works:

```sh
TRIES=0
until ./target/release/sagemcom login >/dev/null 2>&1; do
  TRIES=$((TRIES + 1))
  if [ "$TRIES" -ge 60 ]; then
    echo "modem did not return within ~5 minutes" >&2
    exit 1
  fi
  sleep 5
done
TZ=UTC date -u +%Y-%m-%dT%H:%M:%SZ | tee "$OUT/back-time.txt"
```

If the loop times out: power-cycle the modem by hand, wait for it, record the failure, and **stop**.
The release is blocked. Do not tag and hope; a modem that needed a physical power-cycle is a finding.

---

## 6. Verify recovery

```sh
./target/release/sagemcom info -o json  > "$OUT/post-info.json"
./target/release/sagemcom wan  -o json  > "$OUT/post-wan.json"
jq '{RebootCount, UpTime}' "$OUT/post-info.json"
jq '.status' "$OUT/post-wan.json"
curl -fsS -o /dev/null -w '%{http_code}\n' https://www.google.com/generate_204
```

Pass requires all three:

1. `RebootCount` incremented (or `UpTime` reset — record which one the firmware exposes), and
2. WAN status is up, and
3. an internet site probe succeeds.

The operator wrapper (`scripts/operator/reboot-acceptance.sh --i-am-the-operator`) enforces this
sequence itself: it first proves the modem actually **dropped** (a modem that never drops did not
reboot), then polls its HTTP endpoint until it answers again, then polls `wan --no-cache` until
`.status == UP`, then retries the post reads and the site probe before printing `PASS`. It reads
`SAGEMCOM_HOST`/`SAGEMCOM_PORT` when the modem is not at the default `192.168.1.1:80`.

If any is false, the acceptance failed. Record the literal values; do not retry the reboot to "see if
it works this time".

---

## 7. The daemon path (same window, still operator-only)

The daemon's `POST /v1/reboot` is a second reboot path and must be exercised once, after the manual
path is green. **Do not run any part of this section until every epic is complete and you are onsite
at the modem**; until then the daemon script's live path refuses and no agent runs the live
sequence.

The wrapper is `scripts/operator/daemon-acceptance.sh`. Its live path refuses `AGENT=1`, refuses
`CI=1`, requires `--i-am-the-operator`, and refuses when no control socket exists; `--help` and
`--dry-run` stay readable for anyone and invoke nothing, so run the dry run first and keep the
output. The script never triggers a check: the daemon runs its own cycle, observed in its log.

1. Start the daemon in the foreground with the release candidate and the real `daemon.toml`:

   ```sh
   RUST_LOG=info ./target/release/sagemcom-daemon --config ~/.config/sagemcom/daemon.toml
   ```

   Observe one cycle in the log (`the cycle recorded one failure`, `rebooting the modem`, or no
   warning on success). The first interval is 60 s by default.

2. In another terminal, capture the pre state:

   ```sh
   ./target/release/sagemcom daemon status
   ./target/release/sagemcom wan -o json
   ```

   Record the pre-WAN status and the `RebootCount` from `status`.

3. Exercise the daemon reboot path **once** (never retried):

   ```sh
   ./target/release/sagemcom daemon reboot --yes
   ```

   Expect `202 accepted`. A `409` means the rolling 24 h cap refused it (or a cycle is busy);
   record which. A `400` means the confirmation was not sent — that is a bug in the CLI, not a reboot.

4. Poll and verify exactly as in §5–§6.

5. Capture the post state — post-WAN status and the post `RebootCount` from `daemon status` — and
   confirm the count moved by exactly one for this reboot.

6. Stop the daemon with Ctrl-C or `sagemcom daemon stop`. Do not leave the foreground daemon running
   after the test.

The full sequence with the same captures is what `scripts/operator/daemon-acceptance.sh
--i-am-the-operator` runs; commit its redacted evidence directory (no session id, auth key, cnonce
or cookie) with the manual transcript.

If the cap is exhausted by the manual test plus earlier activity, do not raise `max_reboots_per_day`
just to make the test pass. Record the cap refusal as evidence that the cap works, and either wait
for the window or record the daemon-path reboot as blocked with the reason.

---

## 8. Record the evidence

Set the release variable (non-secret, names the tested commit):

```sh
gh variable set LIVE_ACCEPTANCE_SHA --body "$SHA"
```

The transcript template:

```text
live reboot acceptance — sagemcom-cli-rs <version>
commit: <SHA>
operator: <name>
started (UTC): <pre-time>
modem: <host> port <port> user <user>
firmware/model: <value from info>

pre:   reboot_count=<n> up_time=<...> wan=<up|down> site=<http code>
reboot: command=sagemcom system reboot --yes; result=<return code / dropped>
back (UTC): <back-time>; time to return=<seconds>
post:  reboot_count=<n> up_time=<...> wan=<up|down> site=<http code>
daemon path: status=<...> reboot=<202|409|400> post-count=<n>

result: PASS | FAIL
notes: <anything surprising, or the literal failure>
```

Redaction: keep key names, replace every value that matches the oracle's secret suffix
(`pass(word|phrase)|secret|presharedkey|wepkey|pin|token$`) with `***`; never include the password,
`auth-key`, `pass_hash`, a session id, a nonce, or a cookie. A transcript is evidence, not a
credential dump.

Store the transcript with the release ticket and summarize it in the release notes. Do not commit a
transcript that contains live credential material; if one accidentally does, rotate the credential,
delete the file from history, and record the incident.

---

## 9. Failure handling

| Failure | Meaning | Action |
|---|---|---|
| Login fails before the reboot | credentials/config, not the reboot path | Fix and restart from §3 |
| Reboot request errors before sending | the modem was unreachable; nothing happened | Fix reachability; restart from §3 |
| Modem not back in ~5 min | a real recovery problem | Power-cycle by hand; record FAIL; block the release |
| Back, but `RebootCount` unchanged and `UpTime` not reset | the firmware ignored the reboot | Record FAIL; the must-have is not proven; block the release |
| Back, WAN down | the reboot worked but the uplink did not recover | Wait one more minute and re-check; if still down, record FAIL and block |
| Daemon returns 409 | the cap/cooldown did the right thing | Record it; do not raise the cap to force a pass |
| Daemon returns 400 | missing `confirm` (a CLI bug) | Record FAIL for the daemon path; fix the CLI; re-run |
| Anything unexpected | — | Record the literal line; do not improvise a second reboot |

A failed acceptance is a legitimate outcome. The release is blocked, the finding is fixed on `main`,
and the test runs again on the new candidate. What is forbidden is tagging anyway.

---

## 10. Checklist

- [ ] I am the operator, every epic is complete, and I am onsite at the modem. No agent is running
      this.
- [ ] Candidate SHA is `origin/main` HEAD; binaries built from that SHA; gate green.
- [ ] Pre-flight login, read, WAN and site all pass.
- [ ] Pre-state recorded (`RebootCount`, `UpTime`, WAN, site).
- [ ] Exactly one reboot issued through `sagemcom system reboot --yes`; no retry.
- [ ] Modem returned within ~5 minutes; time-to-return recorded.
- [ ] `RebootCount` incremented or `UpTime` reset; WAN up; site probe succeeds.
- [ ] Daemon path exercised once: `sagemcom daemon reboot --yes` (202, or a recorded 409/400).
- [ ] Transcript written, redacted, stored with the ticket.
- [ ] `LIVE_ACCEPTANCE_SHA` set to the tested commit.
- [ ] Result PASS. If FAIL, the release is blocked and the finding is recorded.

---

## 11. Keeping this file true

The sequence, the assertions and the variable name change in the same PR as
`docs/CI-AND-RELEASE.md` §8 and `release.yml`'s `prepare` guard. The prohibition does not change: no
agent executes this runbook, ever, and the only agent-runnable reboot evidence is a mock or a
`--dry-run` shape.
