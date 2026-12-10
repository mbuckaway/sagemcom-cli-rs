# Probe 07 — fixture manifest and offline verifier

| Field | Value |
|---|---|
| Task | RT07 |
| Status | `PASS` |
| Date | 2026-12-06 |
| Host | `Darwin 27.3.0 arm64` |
| Pinned oracle | `vendor/python-sagemcom-api` @ `3759c4c7c9d17a7d104587655f59173128aa16d1` (`v1.6.0`); `vendor/saltrouter-cli` @ `2a1303c0e5c1b9fd779a87623be5ab954aae6255` |
| Decision unblocked | `RFR-72` — the `PARITY.md` §5 capture-and-promotion procedure |
| Blocking | none |

This probe adds the fixture manifest and its offline verifier. It computes every hash from the
committed bytes, writes `fixtures/python-sagemcom-api/manifest.json`, and proves that
`scripts/fixtures-verify.sh` accepts the 11 fixtures and rejects three kinds of drift. Every command
ran offline. No modem was contacted and no network call was made.

> RE14 note: the directory now holds 90 fixtures (11 oracle-copied, 78 synthesized, 1 live-readonly).
> The probe result stands; the manifest and verifier were extended in RE14.

## 1 Red step — the verifier before the manifest exists

The expectation was written before the manifest existed. With no manifest, the verifier must exit
non-zero and name the missing file. `CI-AND-RELEASE.md` §4.8 fixes the wording of that failure.

Expected: exit `1` and stderr contains
`BLOCKING: fixtures/python-sagemcom-api/manifest.json is missing`.

Command and observed result:

```console
$ ./scripts/fixtures-verify.sh
BLOCKING: fixtures/python-sagemcom-api/manifest.json is missing
$ echo $?
1
```

The red step held: the script failed for the intended reason, not for a syntax or tool error.

## 2 Green step — measure the fixtures and write the manifest

The manifest values come from `wc -c` and `shasum -a 256` over the committed files. The command
excluded `manifest.json` itself:

```console
$ for f in fixtures/python-sagemcom-api/*.json; do
    [[ "$(basename "$f")" == "manifest.json" ]] && continue
    printf '%s %s %s\n' "$(basename "$f")" "$(wc -c < "$f" | tr -d ' ')" \
      "$(shasum -a 256 "$f" | cut -d' ' -f1)"
  done
```

Observed table (all 11 files):

| Fixture | Bytes | SHA-256 |
|---|---:|---|
| `login_success.json` | 658 | `7f98cd16537c5c470b08bde706e6c3d4ddd48465ebc8c0d889444972f23c3f4b` |
| `login_auth_error.json` | 604 | `8239671a24b938870f08636553eea702580c0d126b48e0f43d429080fb1ea0c3` |
| `login_invalid_session.json` | 136 | `bcc6e0cb49e6b336e3fd1223b078f210deb5beb17eb74763fd7ad502ce689298` |
| `login_retry_error.json` | 361 | `deaab67bb18e62c9ab82679f13589815e38769615823156576ee455a24d082f6` |
| `xpath_value.json` | 1965 | `d9c92530069dc9584ee58d7d8ab82a99dc1a58246344611737e69a635920c316` |
| `xpath_invalid_path.json` | 617 | `4c8e6676a6aaffd0bfc72be8754d83f6c28c9b9f08538a1ea62b7b7ae5af736e` |
| `xpath_unknown_path_error.json` | 362 | `da1fb51e254e86c0cd8af342f10aabfe30be27c485c04e563b78c87f40170664` |
| `xpaths_mixed_errors.json` | 840 | `806b3088471a414324a0741fa558e1d0c99290ac69bc0b540d69d9c8f0fde4f2` |
| `device_info.json` | 37654 | `9617e4f235533b15d8b8d82fec28690671ab76f8ee60ac8529778aba712f7c34` |
| `device_info_fallback_partial.json` | 2721 | `a969ae0e9d293eebd3cbb81d67a3824db8cf0af4c6db94cc827f86667b3a9093` |
| `hosts.json` | 4431 | `3af43eea8bab154b5db4329cdf4fca903054565bf8b9496310ae31281e821a6b` |

Every value equals the `PARITY.md` §5.1 row. The manifest follows the §5.3 schema:

- `schema` is `1`.
- `pin` holds both full 40-hex commit ids.
- `fixtures` has 11 entries. Each entry has `sha256`, `bytes`, `kind`, `capture`,
  `source_assertion`, and `tier`.
- `kind` is `oracle` for all 11 files. They are MIT test data copied from the oracle.
- `source_assertion` is `tests/unit/…:line` for 9 files. It is `"none"` for `device_info.json` and
  `hosts.json`; `PARITY.md` §5.1 says no source test asserts them.
- `capture` cites the source test path where one exists. The two unasserted files cite their
  definition in `tests/conftest.py` and say they are unasserted.

### 2.1 Tier rule

The tier is the highest tier among the rows the fixture serves in `PARITY.md` §5.1. A fixture that
serves a `byte` row is `byte`. A fixture that serves only `semantic` rows is `semantic`.

| Fixture | `PARITY.md` §5.1 rows it serves | Tier |
|---|---|---|
| `login_success.json` | `login`, `logout`, envelope | `byte` |
| `login_auth_error.json` | `login` (`byte`), `XMO_AUTHENTICATION_ERR` | `byte` |
| `login_invalid_session.json` | session reset, `XMO_INVALID_SESSION_ERR` | `semantic` |
| `login_retry_error.json` | `get_encryption_method`, lockout map | `semantic` |
| `xpath_value.json` | `get_value_by_xpath` | `byte` |
| `xpath_invalid_path.json` | `XMO_INVALID_PATH_ERR` | `semantic` |
| `xpath_unknown_path_error.json` | suppression, `XMO_UNKNOWN_PATH_ERR` | `semantic` |
| `xpaths_mixed_errors.json` | `get_values_by_xpaths` | `byte` |
| `device_info.json` | `get_device_info` (unproven) | `semantic` |
| `device_info_fallback_partial.json` | `get_device_info` fallback | `semantic` |
| `hosts.json` | `get_hosts` (unproven) | `semantic` |

`PARITY.md` §5.1 lists the two error fixtures under their error rows, which are `semantic` in §3.3.
Their bytes are still committed and hashed. A fixture tier is not a row status: every row stays
`unverified` (§2.3).

### 2.2 Verifier green run

Command and observed result:

```console
$ ./scripts/fixtures-verify.sh
OK: 11 fixtures verified against /Users/mark/src/sagemcom-cli-rs/scripts/../fixtures/python-sagemcom-api/manifest.json
$ echo $?
0
```

The script picks `sha256sum` first and falls back to `shasum -a 256`. It parses the manifest with
Bash and `sed`; it has no `jq` dependency. It reads no file outside the fixture root and opens no
socket.

## 3 Negative cases — drift must fail

Each case used a fresh scratch copy under `/tmp`, prepared with
`cp fixtures/python-sagemcom-api/*.json /tmp/<scratch>/`. The manifest stays in the repository;
`--root` changes only the directory that holds the fixtures. The commands below show each mutation
and the verifier run.

### 3.1 One changed byte

```console
$ rm -rf /tmp/rt07-scratch-changed && mkdir /tmp/rt07-scratch-changed
$ cp fixtures/python-sagemcom-api/*.json /tmp/rt07-scratch-changed/
$ printf 'X' | dd of=/tmp/rt07-scratch-changed/xpath_value.json bs=1 seek=100 count=1 conv=notrunc
$ ./scripts/fixtures-verify.sh --root /tmp/rt07-scratch-changed
ERROR: changed fixture: xpath_value.json (sha256 589e1590a19a98b4e87197309590e5aad9286c02cfab565936bc23ee047d1a76, manifest d9c92530069dc9584ee58d7d8ab82a99dc1a58246344611737e69a635920c316)
ERROR: verification failed: 1 problem(s)
$ echo $?
1
```

### 3.2 One extra file

```console
$ mkdir /tmp/rt07-scratch-extra
$ cp fixtures/python-sagemcom-api/*.json /tmp/rt07-scratch-extra/
$ printf '{"extra":true}\n' > /tmp/rt07-scratch-extra/unexpected_extra.json
$ ./scripts/fixtures-verify.sh --root /tmp/rt07-scratch-extra
ERROR: extra fixture not in manifest: unexpected_extra.json
ERROR: verification failed: 1 problem(s)
$ echo $?
1
```

### 3.3 One missing file

```console
$ mkdir /tmp/rt07-scratch-missing
$ cp fixtures/python-sagemcom-api/*.json /tmp/rt07-scratch-missing/
$ rm /tmp/rt07-scratch-missing/login_auth_error.json
$ ./scripts/fixtures-verify.sh --root /tmp/rt07-scratch-missing
ERROR: missing fixture: login_auth_error.json
ERROR: verification failed: 1 problem(s)
$ echo $?
1
```

All three cases exit non-zero and name the exact file. The manifest copy inside a scratch root is
skipped by name, because `manifest.json` is metadata and not a fixture.

## 4 Redaction checklist

The oracle redaction rule is `SECRET_KEY` at `output.py:8` and `WRITE_ONLY` at `output.py:9`:

- Secret-key regex, case-insensitive:
  `(pass(word|phrase)|secret|presharedkey|wepkey|pin|token)$`.
- Exempt write-only sentinels: `""`, `_XMO_WRITE_ONLY_`, `_XMO_UNDEFINED_WRITE_ONLY_`.
- A value is exempt only when it is a string and equals one of the sentinels. Every other value
  under a matching key is redacted to `"***"` before a fixture is written.

The committed fixtures were scanned for matching keys. The scan printed key paths only, never a
value:

```console
$ python3 - <<'PY'
import json, re, glob
pat = re.compile(r'(pass(word|phrase)|secret|presharedkey|wepkey|pin|token)$', re.IGNORECASE)
def keys(o):
    if isinstance(o, dict):
        for k, v in o.items():
            yield k
            yield from keys(v)
    elif isinstance(o, list):
        for v in o:
            yield from keys(v)
for f in sorted(glob.glob('fixtures/python-sagemcom-api/*.json')):
    if f.endswith('manifest.json'):
        continue
    hits = sorted(k for k in keys(json.load(open(f))) if pat.search(k))
    print(f, len(hits), hits)
PY
fixtures/python-sagemcom-api/device_info.json 0 []
fixtures/python-sagemcom-api/device_info_fallback_partial.json 0 []
fixtures/python-sagemcom-api/hosts.json 0 []
fixtures/python-sagemcom-api/login_auth_error.json 0 []
fixtures/python-sagemcom-api/login_invalid_session.json 0 []
fixtures/python-sagemcom-api/login_retry_error.json 0 []
fixtures/python-sagemcom-api/login_success.json 0 []
fixtures/python-sagemcom-api/xpath_invalid_path.json 0 []
fixtures/python-sagemcom-api/xpath_unknown_path_error.json 0 []
fixtures/python-sagemcom-api/xpath_value.json 0 []
fixtures/python-sagemcom-api/xpaths_mixed_errors.json 0 []
```

Result: zero matches in all 11 fixtures. No committed fixture carries a secret-like key.

### 4.1 `gitleaks`

The fixture directory scan:

```console
$ gitleaks dir fixtures/python-sagemcom-api --config .gitleaks.toml
1:42PM INF scanned ~53784 bytes (53.78 KB) in 21.5ms
1:42PM WRN leaks found: 1
$ echo $?
1
```

The one finding is a `generic-api-key` false positive at `manifest.json:4`. That line is the
`python-sagemcom-api` pin, a public 40-hex commit id already recorded in `PARITY.md` §1.1 and
`PINS.md:22`. It is not a credential. The fixtures alone are clean:

```console
$ gitleaks dir /tmp/rt07-fixtures-only --config .gitleaks.toml
1:42PM INF scanned ~50349 bytes (50.35 KB) in 11.4ms
1:42PM INF no leaks found
$ echo $?
0
```

No secret was added to the manifest, the fixtures, or this probe. The pin is a commit hash and must
stay exact.

## 5 Agent-safe capture rehearsal

RT07 rehearses the four agent-safe captures in `PARITY.md` §5.4. It runs none of them, because the
capture harness lands in RT119. The list fixes the source-side assertion and the redaction rule for
each capture.

| Capture | Oracle call | Source-side assertion | Fixture | Redaction |
|---|---|---|---|---|
| `login` (SHA512) | `SagemcomClient.login()` (`client.py:555-573`) | returns `True`; session id and nonce are non-null; one `logIn` action with the expected digest | `login_success.json`, `login_auth_error.json` | replace a real `pass_hash`, session id, nonce or cookie with the oracle test values |
| `getValue` (non-secret) | `get_value_by_xpath("Device/DeviceInfo/ModelName")` (`client.py:642-651`) | returns the expected value; the xpath is percent-encoded with safe set `/=[]'@"` | `xpath_value.json` | scan every key with the §4 regex |
| WAN status | `get_value_by_xpath('Device/IP/Interfaces/Interface[Alias="IP_DATA"]')` (`cli.py:880-917`) | projected `status/ifname/ipv4/ipv6/stats` match `cli.py:892-916` | `wan_ip_data.json` (new, RT119) | scan every key with the §4 regex |
| `--dry-run` reboot | `saltrouter system reboot --dry-run` (`cli.py:1619-1625`) | stdout is `{"dry_run":true,"actions":[…]}`; no client or transport is constructed (`cli.py:129-133`) | `reboot_dry_run.json` (new, RT119) | scan every key with the §4 regex |

The reboot row is shape only and sends nothing. A live reboot is operator-only (`AGENTS.md`). The
two new fixtures are not committed by RT07; the manifest therefore has 11 entries. RT119 adds the
new rows and their hashes.

## 6 Decision and blocking

- **Decision unblocked:** `RFR-72`. `PARITY.md` §5.3 step 4 now has its script, and the manifest
  that §5.1 called "not found" exists.
- **Row status:** no parity row moves. A manifest and a verifier do not prove a target contract. All
  156 oracle rows stay `unverified` (`PARITY.md` §2.3).
- **Blocking:** none. Every command ran offline.

The verifier is 150 lines (127 non-comment). That is above the 100-line shell guideline. It stays
Bash because RT07 requires Bash 3.2 with no `jq`; if the manifest parsing grows, it should move to
Python.

## 7 Cleanup

The scratch roots `/tmp/rt07-scratch-changed`, `/tmp/rt07-scratch-extra`,
`/tmp/rt07-scratch-missing` and `/tmp/rt07-fixtures-only`, plus the gitleaks report
`/tmp/rt07-gitleaks.json`, were deleted after the probe. They were outside the repository. The probe
added only the four intended paths.

Repository status after the probe is recorded in the task report.
