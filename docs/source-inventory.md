# source-inventory.md — fact base for the Sagemcom port

Provenance: the two behavior oracles are pinned in [`docs/PINS.md`](PINS.md) (python-sagemcom-api
`v1.6.0` = `3759c4c`; saltrouter-cli = `2a1303c`). Facts below were read from `vendor/` on 2026-12-05;
every claim cites `file:line`. Corrections from the plan-create review are marked **[verified]**.

## A. python-sagemcom-api (the API oracle)

### A1. Modules → file → LOC
| module | file | LOC | code |
|---|---|---:|---:|
| `sagemcom_api` | `sagemcom_api/__init__.py` | 1 | 0 |
| `sagemcom_api.const` | `const.py` | 20 | 15 |
| `sagemcom_api.enums` | `enums.py` | 22 | 12 |
| `sagemcom_api.exceptions` | `exceptions.py` | 64 | 13 |
| `sagemcom_api.models` | `models.py` | 190 | 144 |
| `sagemcom_api.action_error_exception_handler` | `action_error_exception_handler.py` | 92 | 59 |
| `sagemcom_api.client` | `client.py` | 926 | 681 |
| **total** | 7 files | **1,315** | **924** |

Tests: 5 files, 60 test functions, 11 JSON fixtures. `const.py`: `API_ENDPOINT="/cgi/json-req"`,
`DEFAULT_TIMEOUT=15`, `DEFAULT_USER_AGENT="Python_Sagemcom"`.

### A2. Wire protocol
- **Legacy:** `POST /cgi/json-req`, form field `req` = compact JSON (`client.py:208,310`). Envelope
  `{"request":{"id","session-id","priority","actions","cnonce","auth-key"}}` (`client.py:297-308`).
- **Digests** (`client.py:172-197`): `hash=md5|sha512`; `credential=hash(user:server_nonce:hash(password))`;
  `auth-key=hash(credential:request_id:cnonce:JSON:/cgi/json-req)`. `MD5_NONCE` = `md5(md5(user::md5(pass)):0:<n>:JSON:/cgi/json-req)`.
  `NONE` passes through.
- **`cnonce` = `randrange(0, 500000)`** (`__generate_nonce`, default `upper_limit=500000`, `client.py:151-153,294,305`)
  **[verified]**. `MD5_NONCE` reuses `_current_nonce`; the `UINT_MAX` branch runs only when it is
  `None` (`client.py:165`). The earlier "0..UINT_MAX" claim is **refuted**.
- **Session:** legacy `session-id` int in the envelope; REST uses a firmware-set cookie. `_session_owned`
  tracks ownership; the cookie jar is `unsafe` (accepts IP-host cookies) only for REST (`client.py:100-127`).
- **REST `/api/v1`** (`client.py:409,578,746,808,819,885`): login/logout, device, home|hosts, device/reboot.
- **Retry** `client.py:232-251`: `__post` retries `ClientConnectorError`/`ClientOSError`/
  `ServerDisconnectedError` (5 tries); `__post_once` retries only `ClientConnectorError` (reboot/speed
  test). Public methods add an auth/session policy (`max_tries=2`, `on_backoff=retry_login`) (`client.py:653-663`).

### A3. Error → exception (two stages, keyed on description strings)
Request level (`action_error_exception_handler.py:48-52`): `XMO_AUTHENTICATION_ERR→AuthenticationException`,
`XMO_ACCESS_RESTRICTION_ERR→AccessRestrictionException`, `XMO_MAX_SESSION_COUNT_ERR→MaximumSessionCountException`,
`XMO_LOGIN_RETRY_ERR→LoginRetryErrorException`. Action level (only when request is `XMO_REQUEST_ACTION_ERR`):
`XMO_NON_WRITABLE_PARAMETER_ERR→NonWritableParameterException`, `XMO_INVALID_PATH_ERR`/`XMO_UNKNOWN_PATH_ERR→UnknownPathException`
(suppressed iff `ignore_unknown_paths`), else `UnknownException`. `XMO_INVALID_SESSION_ERR→InvalidSessionException`
is handled in `client.__send` (`client.py:279-283`). Transport → `BadRequest`/`UnsupportedHost`/`Unknown`
(400/404/other), `LoginTimeoutException`, `LoginConnectionException`, `ConnectionError`. Inheritance:
`AuthenticationException <: UnauthorizedException` (`exceptions.py:30`) — preserve catch-equivalence.

### A4. Models (all `@dataclass`, custom `**kwargs` drops unknown keys)
- `Device` (37 fields, `models.py:11-69`; `uid`, `alias`, `phys_address`, `ip_address`,
  `address_source`, `dhcp_client`, `lease_time_remaining`, `associated_device`, `layer1_interface`,
  `layer3_interface`, `vendor_class_id`, `client_id`, `user_class_id`, `host_name`, `active`,
  `lease_start`, `lease_duration`, `interface_type`, `detected_device_type`, `active_last_change`,
  `user_friendly_name`, `user_host_name`, `user_device_type`, `icon`, `room`, `blacklist_enable`,
  `blacklisted`, `unblock_hours_count`, `blacklist_status`, `blacklisted_according_to_schedule`,
  `blacklisted_schedule`, `hidden`, `options`, `vendor_class_idv6`, `ipv4_addresses`,
  `ipv6_addresses`, `device_type_association`); derived `id`=`phys_address.upper()`,
  `name`=`user_host_name or host_name`.
- `DeviceInfo` (37 fields, `mac_address` required, `models.py:74-127`; `mac_address`, `serial_number`,
  `manufacturer`, `model_name`, `model_number`, `software_version`, `hardware_version`,
  `bootloader_version`, `device_category`, `manufacturer_oui`, `product_class`, `description`,
  `additional_hardware_version`, `additional_software_version`, `external_firmware_version`,
  `internal_firmware_version`, `gui_firmware_version`, `guiapi_version`, `provisioning_code`,
  `up_time`, `first_use_date`, `mode`, `country`, `reboot_count`, `nodes_to_restore`, `router_name`,
  `reboot_status`, `reset_status`, `update_status`, `SNMP`, `first_connection`, `build_date`,
  `spec_version`, `CLID`, `flush_device_log`, `locations`, `api_version`).
- `PortMapping` (19 fields, `uid`/`enable` required, `models.py:132-167`; `uid`, `enable`, `status`,
  `alias`, `external_interface`, `all_external_interfaces`, `lease_duration`, `external_port`,
  `external_port_end_range`, `internal_interface`, `internal_port`, `protocol`, `service`,
  `internal_client`, `public_ip`, `description`, `creator`, `target`, `lease_start`) — **no
  fixture/test**.
- `SpeedTestResult` (6 fields, `models.py:171-190`; `timestamp`, `selected_server_address`,
  `block_traffic`, `latency`, `upload`, `download`) — **no fixture/test**; local-time timestamp.
- Legacy responses decamelized by `humps.decamelize` (`client.py:228`). **[verified caveat]** fields
  `SNMP`/`CLID`/`gui_firmware_version`/`guiapi_version` only populate if pyhumps emits those exact
  strings — settle with `uv run python -c "import humps; …"` before the Rust serde mapping.

### A5. Seams a port must abstract
`HttpTransport` (post_form/request); session owned-vs-borrowed; cookie-jar "accept IP-host cookies"
policy (reproduce aiohttp's default rejection); total `ClientTimeout(15)`; three retry policies
(idempotent / non-idempotent / auth-session re-login); TLS `verify_ssl`; `Rng` (reproducible nonces);
`Clock` (local-time formatting); JSON codec + lossy-UTF-8 fallback; form encoder (`req=<json>`); key-case
rewriting (drop the runtime rewriter, use serde renames); no subprocess/files/env/logging seams.

### A6. Dependencies (`pyproject.toml`)
`requires-python >=3.11`; runtime `aiohttp 3.14.5`, `pyhumps 3.8.0`, `backoff 2.2.1`; build `hatchling`.

### A7. Idioms that do not translate 1:1
Exception-type-driven control flow (AUTO fallback, REST fallback, `contextlib.suppress`); decorator
retry with a side-effecting `on_backoff`; two `__post` helpers differing only by retried set; dynamic
dict protocol; recursive `humps.decamelize`; `**kwargs`-swallowing constructors (do **not** add
`deny_unknown_fields`); `isinstance` coercion (`__to_bool`); aiohttp async context-manager response;
non-crypto RNG for a token; local-time formatting; `urllib.parse.quote` custom safe set; compact JSON +
form encoding (build bytes; envelope must be a struct); stringly-typed fallback detection; `zip(strict=True)`.

### A8. Test/fixture inventory
`tests/unit/test_action_error_handler.py` (golden error map), `test_encryption_method.py` (probe order +
lockout), `test_request_retries.py` (non-idempotent sent once), `test_client_basic.py` (1,279 LOC, 49
tests — primary oracle), `tests/conftest.py`. Fixtures: `login_success`, `login_auth_error`,
`login_invalid_session`, `login_retry_error`, `xpath_value`, `xpath_invalid_path`,
`xpath_unknown_path_error`, `xpaths_mixed_errors`, `device_info`, `device_info_fallback_partial`, `hosts`.

## B. saltrouter-cli (the CLI oracle)

### B1. Modules → file → LOC
| module | file | LOC | code |
|---|---|---:|---:|
| `saltrouter_cli` | `__init__.py` | 14 | 9 |
| `__main__` | `__main__.py` | 3 | 2 |
| `saltrouter_cli.cli` | `cli.py` | 1715 | 1423 |
| `saltrouter_cli.client` | `client.py` | 358 | 294 |
| `saltrouter_cli.config` | `config.py` | 29 | 23 |
| `saltrouter_cli.output` | `output.py` | 162 | 136 |
| **src total** | | **2281** | **1887** |
| tests | `conftest.py` 141 + `test_cli.py` 115 + `test_client.py` 70 | 326 | 253 |

Python `>=3.14` (PEP 758 `except A, B:`). Embedded `src/saltrouter_cli/data/gui_xpaths.json`:
**368,674 bytes, 3,419 entries** (values `Device/…`), loaded via `importlib.resources` (`cli.py:296-297`).
**Provenance risk** — derived from Sagemcom firmware JS; do not bundle before the risk assessment.

### B2. Digest + envelope
`sha512(f"{user}:{nonce}:{sha512(password)}")` → `sha512(f"{ha1}:{req_id}:{cnonce}:JSON:/cgi/json-req")`
(`client.py:196-197`); form field `req` (`client.py:208`); `cnonce = randint(0, UINT_MAX)`; request id
wraps at `UINT_MAX`. `XmoClient.rpc("reboot",…)` overwrites params with `{"source":"GUI"}` (`client.py:329-330`).

### B3. Command tree
**70 leaf commands + 10 groups** (`host`, `wifi`, `dhcp`, `portfw`, `dmz`, `firewall`, `ddns`, `upnp`,
`diag`, `system`) + flat top-level (`status info wan fiber lan time voice usb hosts dns leds
get tree describe set add delete rpc batch commands paths login logout`). `leds` is read-only without
MODE, a write with MODE (`cli.py:1480-1493`). `commands` self-introspects the Click tree (`cli.py:272-293`).

### B4. Output / redaction / exit / config / session
- **Formats** `json(compact default)|pretty|jsonl|tsv|raw` (`cli.py:66,109`); `render` (`output.py:95-118`);
  `tsv` unions keys in first-seen order; `emit` = redact → filter → limit → project → render
  (`output.py:130-138`).
- **Redaction** `SECRET_KEY = (pass(word|phrase)|secret|presharedkey|wepkey|pin|token)$` (case-insensitive)
  → `"***"`; exempt `""`, `_XMO_WRITE_ONLY_`, `_XMO_UNDEFINED_WRITE_ONLY_`; applied unless
  `--show-secrets`; before filter/project (`output.py:8-21,130-131`).
- **Exit codes** (`cli.py:37`): 0 ok (implicit), 1 unexpected (defined, unwired), 2 usage, 3 auth,
  4 router, 5 network, 6 needs `--yes`, 7 not-found. Errors = `{"error":{"type","message",…}}` compact
  JSON on stderr (`output.py:141-142`).
- **Config** flags > env > `.env` (`config.py:6,11-25`); env `SALTROUTER_PASSWORD/PW/HOST/USER`;
  `.env` at `./` and `~/.config/saltrouter/.env`; defaults host `192.168.1.1`, user `admin`.
- **Session cache** `$XDG_CACHE_HOME|~/.cache/saltrouter/sha512(base_url|user|sha512(pass))[:16].json`,
  0600, `{session_id,nonce,request_id,created}`, no TTL (server-driven re-login).

### B5. Raw-action primitives
`getValue`/`setValue`/`addChild`/`deleteChild` + arbitrary RPC (`action()` `client.py:88-96`;
`XmoClient.rpc` `:328-331`); action ids assigned at send (`client.py:203`); `getValue` unwraps the
single-key `{Leaf:value}`; multi-node predicate → list (`client.py:291-294`). CLI: `get/set/add/delete/rpc/batch`.

### B6. Dependencies
`requires-python >=3.14`; runtime `click 8.5.0`, `httpx 0.28.1`; build `hatchling`; no path/VCS deps.

### B7. Idioms that do not translate 1:1
PEP 758 except tuples; Click callbacks mutating `ctx.obj` + `expose_value=False` (clap `global=true` +
shared state); decorator applied to 70 nodes; dict insertion order is the output contract (`IndexMap` /
`preserve_order`); compact JSON float repr (`repr` vs ryu); Python `round()` half-to-even; `match` with
implicit `None`; exception hierarchy with side-channel fields; context-manager close; dataclass cache
schema; u32 request-id wrap; non-crypto RNG (inclusive upper bound); `sha2` lowercase hex; `chmod 0600`
(Unix-only); `importlib.resources` → `include_bytes!`; string-method boundaries; monkeypatch +
`httpx.MockTransport` → transport trait; Click `click.File("-")` stdin, bool flag pairs, `Choice`
case-insensitive; httpx implicit form/base_url/raise_for_status; `Self`/PEP 604 unions.

### B8. Tests + data asset
23 tests (12 `test_cli.py`, 11 `test_client.py`); only **9/70** command paths exercised; 61/70
untested; `pretty`/`jsonl`/`raw` untested; redaction tested only for `password`. The digest/envelope/
session cache are the only executable wire pins (`conftest.py:63-66`). No golden fixture files.

## C. Consumer handoff (for the plan-create docs)
- **Architect:** 6 modules / 2,281 LOC; single transport choke point `XmoClient._post` (`client.py:191-211`);
  70 commands funnel through `request()` (`client.py:245-272`) except `system logs` (`cli.py:1681`).
- **Technical PM:** 70 leaf commands + 10 groups; 23 tests; 368,674-byte asset; 61/70 commands untested.
- **Interoperability engineer:** digests + envelope + session cache as in §B2/B4; preserve `"***"`,
  `_XMO_WRITE_ONLY_`, `_XMO_UNDEFINED_WRITE_ONLY_` verbatim.

## D. Open findings / caveats
- **[verified]** python-sagemcom-api `cnonce` = `randrange(0, 500000)`; the `UINT_MAX` branch is
  `MD5_NONCE`-only and only when `_current_nonce is None`.
- pyhumps acronym mapping (`SNMP`/`CLID`/`gui_firmware_version`) unverified until `uv run` (see §A4).
- `PortMapping` and `SpeedTestResult` have no fixture/test in either oracle — synthesize fixtures in
  `PARITY.md`'s capture procedure.
- saltrouter-cli's `gui_xpaths.json` provenance is unresolved — do not bundle until assessed.
- 61/70 CLI commands have no oracle test — the parity matrix must synthesize cases for them.

## E. Additional modem-control leaves (target extension, not oracle)

Source: `fixtures/describe-additional.json` (read-only `sagemcom describe` capture, 2026-12-15,
Sagemcom FAST 5689 fw `2.14.1`; no writes performed). This is **not** an oracle fixture: the two
frozen oracles have no equivalent commands. Aliased predicates are quoted in the fixture as shown.
The v1.4.0 command shapes that use these leaves are in `docs/PARITY.md` §4.7.

| Section | XPath | Type | Writable | Default / enum | Captured value |
|---|---|---|---|---|---|
| `band_steering` | `Device/WiFi/BandSteering/Enable` | boolean | yes | default `false` | `false` |
| `band_steering` | `Device/WiFi/BandSteering/Status` | int32 | no | enum `DISABLED`, `ENABLED`, `ERROR` | `DISABLED` |
| `band_steering` | `Device/WiFi/BandSteering/BsdParameters/BsdScheme` | uint32 | yes | — | `2` |
| `band_steering` | `Device/WiFi/BandSteering/BsdParameters/BSSTransition` | boolean | yes | default `false` | `true` |
| `band_steering` | `Device/WiFi/BandSteering/BsdParameters/LegacyBandSteering` | boolean | yes | default `false` | `true` |
| `band_steering` | `Device/WiFi/BandSteering/BsdParameters/BounceDetection/WindowTime` | uint32 | yes | — | `180` |
| `band_steering` | `Device/WiFi/BandSteering/BsdParameters/BounceDetection/Counts` | uint32 | yes | — | `2` |
| `band_steering` | `Device/WiFi/BandSteering/BsdParameters/BounceDetection/DwellTime` | uint32 | yes | — | `1800` |
| `band_steering` | `Device/WiFi/BandSteering/BsdParameters/PhyRate` | uint32 | yes | — | `0` |
| `band_steering` | `Device/WiFi/BandSteering/BsdParameters/AirtimeSlowestLink` | uint32 | yes | — | `0` |
| `band_steering` | `Device/WiFi/BandSteering/BsdParameters/MessageLevelDebug` | boolean | yes | default `false` | `false` |
| `access_point` | `Device/WiFi/AccessPoints/AccessPoint[Alias="PRIV0"]/WMMEnable` | boolean | yes | default `false` | `true` |
| `access_point` | `Device/WiFi/AccessPoints/AccessPoint[Alias="PRIV0"]/UAPSDEnable` | boolean | yes | default `false` | `true` |
| `access_point` | `Device/WiFi/AccessPoints/AccessPoint[Alias="PRIV0"]/DirectMulticast` | boolean | yes | default `true` | `true` |
| `access_point` | `Device/WiFi/AccessPoints/AccessPoint[Alias="PRIV0"]/MACFiltering/Mode` | int32 | yes | enum `DISABLED`, `BLACKLIST`, `WHITELIST` | `DISABLED` |
| `access_point` | `Device/WiFi/AccessPoints/AccessPoint[Alias="PRIV0"]/MACFiltering/MACAddresses` | list | yes | — | `<node>` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/AutoChannelRefreshPeriod` | uint32 | yes | default `900` | `900` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/ExtensionChannel` | int32 | yes | enum `ABOVECONTROLCHANNEL`, `BELOWCONTROLCHANNEL`, `AUTO` | `AUTO` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/GuardInterval` | int32 | yes | enum `400NSEC`, `800NSEC`, `1XLTF_0_8US`, `1XLTF_1_6US`, `2XLTF_0_8US`, `2XLTF_1_6US`, `4XLTF_0_8US`, `4XLTF_3_2US`, `AUTO` | `AUTO` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/BeaconPeriod` | uint32 | yes | default `100` | `100` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/DTIMPeriod` | uint32 | yes | default `1` | `1` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/FragmentationThreshold` | uint32 | yes | default `2346` | `2346` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/RTSThreshold` | uint32 | yes | default `2347` | `2347` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/RetryLimit` | uint32 | yes | default `7` | `7` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/LongRetryLimit` | uint32 | yes | default `6` | `6` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/PreambleType` | int32 | yes | default `2`; enum `SHORT`, `LONG`, `AUTO` | `AUTO` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/PacketAggregationEnable` | boolean | yes | default `false` | `true` |
| `radio` | `Device/WiFi/Radios/Radio[Alias="RADIO2G4"]/MCS` | int32 | yes | — | `-1` |
| `host` | `Device/Hosts/Hosts/Host[@uid="1"]/UnblockHoursCount` | uint32 | yes | default `0` | `0` |
| `host` | `Device/Hosts/Hosts/Host[@uid="1"]/Hidden` | boolean | yes | default `false` | `false` |
| `host` | `Device/Hosts/Hosts/Host[@uid="1"]/BlacklistStatus` | boolean | no | default `false` | `false` |
| `firewall` | `Device/Firewall/PortScanDetection` | boolean | yes | default `false` | `false` |
| `firewall` | `Device/Firewall/BlockFragmentedIPPackets` | boolean | yes | default `false` | `false` |
| `time` | `Device/Time/Enable` | boolean | yes | default `false` | `true` |
| `time` | `Device/Time/NTPServer1` | str | yes | — | `time.nrc.ca` |
| `time` | `Device/Time/NTPServer2` | str | yes | — | `ntp2.cmc.ec.gc.ca` |
| `time` | `Device/Time/NTPServer3` | str | yes | — | `""` |
| `time` | `Device/Time/NTPServer4` | str | yes | — | `""` |
| `time` | `Device/Time/NTPServer5` | str | yes | — | `""` |
| `time` | `Device/Time/LocalTimeZone` | str | yes | — | `EST5EDT,M3.2.0,M11.1.0` |
| `time` | `Device/Time/NTPSyncInterval` | uint32 | yes | default `24` | `1` |
| `dns` | `Device/DNS/Relay/Enable` | boolean | yes | default `false` | `true` |
| `dns` | `Device/DNS/Relay/CacheSize` | uint32 | yes | default `150` | `100` |
| `dns` | `Device/DNS/Client/Enable` | boolean | yes | default `false` | `true` |
| `dns` | `Device/DNS/Relay/Forwardings/Forwarding[@uid="1"]/DNSServer` | str | yes | — | `""` |
| `dns` | `Device/DNS/Relay/Forwardings/Forwarding[@uid="1"]/Enable` | boolean | yes | default `false` | `false` |

The describe capture is read-only and records no writes.
