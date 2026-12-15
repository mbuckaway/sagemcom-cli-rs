# sagemcom-cli-rs — Additional Modem Controls: Detailed Plan

**Date:** 2026-12-14
**Target repo:** `mbuckaway/sagemcom-cli-rs`
**Live device used for evidence:** Sagemcom FAST 5689 (`SagemcomFast5689_Bell`, fw `2.14.1`,
`RouterName VIRGIN945`, XGS-PON / `WAN Type XGSPON`, ONT serial `SMBS032C8FA0`), at `192.168.2.1`.

**Goal:** give the `sagemcom` CLI first-class read/write commands for the additional modem features
that are settable through the raw XMO XPath tree but are not covered by the current 70-command
surface. Every feature below must be readable **and** settable by the CLI (with `--dry-run`),
validated, tested, and documented.

**Status (release v1.4.0):** implemented as target extensions. Verification used the read-only
`fixtures/describe-additional.json` capture and fake-modem tests with `--dry-run`; **no live writes
or reboots were performed** during implementation.

**Already done on the live modem (2026-12-14):**
`sagemcom set "Device/WiFi/BandSteering/Enable" true` succeeded.
Read-back: `enable: true`, `status: "DISABLED"` (see note in §4.1 — the status field lags until the
Wi-Fi stack reloads the setting).

---

## 1. Scope

**In scope:** read + write CLI commands (plus tests, docs, parity notes) for the verified writable
leaves in §2. All commands are implemented in v1.4.0 as target extensions; no live writes or
reboots were performed — the shapes come from the read-only describe fixture and fake-modem tests.

**Out of scope / explicitly removed from the candidate list:** see §3. No reboot, factory-reset,
password or arbitrary delete leaf is added; the only destructive write is `dns set --forward-remove`
(`deleteChild`, requiring `--yes` unless `--dry-run`). Existing oracle command output shapes are
unchanged; the only additive field is `forwardings` on the `dns` read.

---

## 2. Verified capability inventory (evidence: `sagemcom describe` / `sagemcom get`)

All rows below returned `writable: true` from `sagemcom describe` unless marked read-only.
Types/enums/defaults are as returned by the router. The read-only capture
`fixtures/describe-additional.json` (2026-12-15) is the canonical fixture for the 46 leaves below;
the "CLI today" column preserves the pre-implementation inventory from 2026-12-14, and §4 is the
implemented command mapping. XPath predicates for aliased list nodes require quotes:
`AccessPoint[Alias="<ap>"]`, `Radio[Alias="<radio>"]`, `Host[@uid="<uid>"]` and
`Forwarding[@uid="<uid>"]`.

### 2.1 Band steering — `Device/WiFi/BandSteering`

| Leaf (relative to `Device/WiFi/BandSteering/`) | Type | Current | Restrictions/default | CLI today |
|---|---|---|---|---|
| `Enable` | boolean | `true` set 2026-12-14; fixture value `false`, default `false` | writable, kind `config` | **none** |
| `Status` | int32 | `DISABLED` | **read-only**; enum `DISABLED`, `ENABLED`, `ERROR` | **none** |
| `BsdParameters/BsdScheme` | uint32 | `2` | writable | **none** |
| `BsdParameters/BSSTransition` | boolean | `true` | writable, default `false` | **none** |
| `BsdParameters/LegacyBandSteering` | boolean | `true` | writable, default `false` | **none** |
| `BsdParameters/BounceDetection/WindowTime` | uint32 | `180` | writable | **none** |
| `BsdParameters/BounceDetection/Counts` | uint32 | `2` | writable | **none** |
| `BsdParameters/BounceDetection/DwellTime` | uint32 | `1800` | writable | **none** |
| `BsdParameters/PhyRate` | uint32 | `0` | writable | **none** |
| `BsdParameters/AirtimeSlowestLink` | uint32 | `0` | writable | **none** |
| `BsdParameters/MessageLevelDebug` | boolean | `false` | writable, default `false` | **none** |

### 2.2 Wi-Fi access-point extras — `Device/WiFi/AccessPoints/AccessPoint[Alias="<ap>"]`

`wifi set` already covers SSID, password, security mode, enable, hidden
(`SSIDAdvertisementEnabled`), isolation (`IsolationEnable`), and WPS. These are **missing**:

| Leaf | Type | Current (`PRIV0`) | Restrictions | CLI today |
|---|---|---|---|---|
| `WMMEnable` | boolean | `true` | writable, default `false` | **none** |
| `UAPSDEnable` | boolean | `true` | writable, default `false` | **none** |
| `DirectMulticast` | boolean | `true` | writable, default `true` | **none** |
| `MACFiltering/Mode` | int32 | `DISABLED` | enum `DISABLED`, `BLACKLIST`, `WHITELIST` | **none** |
| `MACFiltering/MACAddresses` | list | `<node>` | writable; fixture exposes no child element name | **none** |

### 2.3 Wi-Fi radio advanced settings — `Device/WiFi/Radios/Radio[Alias="<radio>"]`

`wifi radio-set` already covers `Channel`/`AutoChannelEnable` (via `--channel auto`),
`OperatingChannelBandwidth`, `Enable`, `TransmitPower`. These are **missing**:

| Leaf | Type | Current (`RADIO2G4`) | Restrictions/enum | CLI today |
|---|---|---|---|---|
| `AutoChannelRefreshPeriod` | uint32 | `900` | writable | **none** |
| `ExtensionChannel` | int32 | `AUTO` | enum `ABOVECONTROLCHANNEL`, `BELOWCONTROLCHANNEL`, `AUTO` | **none** |
| `GuardInterval` | int32 | `AUTO` | enum `400NSEC`, `800NSEC`, `1XLTF_0_8US`, `1XLTF_1_6US`, `2XLTF_0_8US`, `2XLTF_1_6US`, `4XLTF_0_8US`, `4XLTF_3_2US`, `AUTO` | **none** |
| `BeaconPeriod` | uint32 | `100` | writable | **none** |
| `DTIMPeriod` | uint32 | `1` | writable | **none** |
| `FragmentationThreshold` | uint32 | `2346` | writable | **none** |
| `RTSThreshold` | uint32 | `2347` | writable | **none** |
| `RetryLimit` | uint32 | `7` | writable | **none** |
| `LongRetryLimit` | uint32 | `6` | writable | **none** |
| `PreambleType` | int32 | `AUTO` | enum `SHORT`, `LONG`, `AUTO`; default `2` | **none** |
| `PacketAggregationEnable` | boolean | `true` | writable | **none** |
| `MCS` | int32 | `-1` | writable | **none** |

### 2.4 Host / parental-control controls — `Device/Hosts/Hosts/Host[@uid="<uid>"]`

`host` currently has `show`, `rename`, `set-type`, `forget`. These are **missing**:

| Leaf | Type | Current | Restrictions | CLI today |
|---|---|---|---|---|
| `UnblockHoursCount` | uint32 | `0` | writable, default `0` | **none** |
| `Hidden` | boolean | `false` | writable, default `false` | **none** |
| `BlacklistStatus` | boolean | `false` | **read-only** (state of the block timer) | exposed via `host show` JSON only (the raw host object already carries it) |

Semantics of `UnblockHoursCount` (block-for-N-hours vs remaining-unblock countdown) are **not yet
confirmed** — see Phase 0.

### 2.5 Firewall extras — `Device/Firewall`

`firewall` currently has `show`, `level`, `ping`. These writable leaves are shown by `firewall show`
but have **no setter**:

| Leaf | Type | Current | CLI today |
|---|---|---|---|
| `PortScanDetection` | boolean | `false` | **none** |
| `BlockFragmentedIPPackets` | boolean | `false` | **none** |

### 2.6 Time / NTP — `Device/Time`

`time` is read-only. These are writable and have **no setter**:

| Leaf | Type | Current | CLI today |
|---|---|---|---|
| `Enable` | boolean | `true` | **none** |
| `NTPServer1` … `NTPServer5` | string | `time.nrc.ca`, `ntp2.cmc.ec.gc.ca`, `""`, `""`, `""` (fixture 2026-12-15) | **none** |
| `LocalTimeZone` | string | `EST5EDT,M3.2.0,M11.1.0` | **none** |
| `NTPSyncInterval` | uint32 | `1` (fixture default `24`) | **none** |

### 2.7 DNS resolver config — `Device/DNS`

`dns` is read-only (`dhcp set --dns` only changes the DNS offers pushed to DHCP clients — a
different layer). These are writable and have **no setter**:

| Leaf | Type | Current | CLI today |
|---|---|---|---|
| `Relay/Enable` | boolean | `true` | **none** |
| `Relay/CacheSize` | uint32 | `100` | **none** |
| `Client/Enable` | boolean | `true` | **none** |
| `Relay/Forwardings/Forwarding[@uid="<uid>"]/DNSServer` | string (max 45) | `""` | **none** |
| `Relay/Forwardings/Forwarding[@uid="<uid>"]/Enable` | boolean | per uid | **none** |

The fixture's quoted predicates are `AccessPoint[Alias="PRIV0"]`, `Radio[Alias="RADIO2G4"]`,
`Host[@uid="1"]` and `Forwarding[@uid="1"]`; the implementation quotes predicates for every supplied
alias or uid.

---

## 3. Triage — what to include, what to remove

"Remove" decisions remove candidates from the implementation scope. Reasons are grounded in the
`tree`/`describe` exploration on the live device.

### 3.1 Include (settable, user-meaningful, CLI has no setter)

| Feature | § | Priority |
|---|---|---|
| Band steering | 2.1 | P1 (primary; already tested live) |
| Wi-Fi AP extras + MAC filtering | 2.2 | P2 |
| Wi-Fi radio advanced | 2.3 | P2 |
| Host block/hide | 2.4 | P2 |
| Firewall extras | 2.5 | P3 |
| NTP/time config | 2.6 | P3 |
| DNS resolver config | 2.7 | P3 |

### 3.2 Remove (excluded, with reason)

| Candidate | Reason to remove |
|---|---|
| **QoS / SQM / traffic shaping** | **Does not exist** in the 5689 firmware data model. Full depth-2 `tree` + grep for `qos|sqm|shape|traffic|priority|class|queue|wmm|bandwidth|limit|rate` returns no shaping node. Nothing to expose. |
| `Services/BellBandwidthMonitoring`, `BellNetworkCfg/BandwidthMonitoring` | Read-only usage metering (Bell byte accounting), not a user settable feature. |
| `Services/Plume` | Bell cloud mesh platform control (`Enable: FullControl`, no Plume pods present); not a local QoS/shaping feature. |
| `Services/BellNetworkCfg` | Bell provisioning/ISP config; not user-facing. |
| `Device/WiFi/BandSteering/Status`, radio `stats`/RMON, `NeighboringWiFiDiagnostic` | Read-only/diagnostic, no setter (Status is surfaced on the band-steering read command, `wifi steering show`). |
| `Host/BlacklistStatus` | Read-only derived state; controlled through `UnblockHoursCount`. |
| Already covered by existing CLI | LEDs, UPnP, port forwarding, DMZ, DDNS, DHCP pool/reservations, firewall level/ping, Wi-Fi SSID/password/security/enable/hidden/isolation/WPS, radio channel/bandwidth/power/enable, host rename/set-type/forget, `time` read, `dns` read, `diag *`. The list is the historical 2026-12-14 inventory; the v1.4.0 additions are in §4. |
| Destructive leaves (`system reboot`, `factory-reset`, `password`, `delete`, `batch`) | Out of scope by policy; no new reboot/factory-reset/password/delete command is added. `dns set --forward-remove` is the only new delete action (`deleteChild`) and requires `--yes` unless `--dry-run`. |

---

## 4. CLI design (implemented surface)

Follow existing conventions: read noun (`wifi radios`, `firewall show`), write suffix
`<noun>-set`/`set` (`wifi radio-set`, `dhcp set`), `-o/--output` on every command, `--dry-run` on
every write leaf (prints the action list and sends nothing). The new writes are non-destructive
`setValue` actions except `dns set --forward-remove`, which sends `deleteChild` and therefore
requires `--yes` unless `--dry-run`. No new command reboots, factory-resets or changes a password,
and no live write or reboot was performed; the verified shapes come from
`fixtures/describe-additional.json` and the fake-modem tests.

### 4.1 Band steering

```
sagemcom wifi steering show                                    # read
sagemcom wifi steering set --dry-run                           # preview
sagemcom wifi steering set --enable | --disable
        [--bsd-scheme N] [--bss-transition on|off] [--legacy-band-steering on|off]
        [--bounce-window N] [--bounce-counts N] [--bounce-dwell N]
        [--phy-rate N] [--slowest-link-airtime N] [--debug on|off]
```

Read projection (JSON keys): `enable`, `status`, `bsd_scheme`, `bss_transition`,
`legacy_band_steering`, `bounce_detection{window_time,counts,dwell_time}`, `phy_rate`,
`airtime_slowest_link`, `message_level_debug`.

Write actions: `setValue` on `Device/WiFi/BandSteering/Enable` and
`Device/WiFi/BandSteering/BsdParameters/<Leaf>` (including the `BounceDetection` leaves). At least
one option is required; no options exits 2 with `nothing to change; pass at least one option`.

**Known behaviour (2026-12-14):** after setting `Enable=true`, the read shows `enable: true` but
`status: "DISABLED"`. The read command presents both (`enable` = configured, `status` = runtime)
and the docs state that `Status` flips after the Wi-Fi stack reloads/reconfigures. Do **not**
reboot the modem to force it in the CLI.

### 4.2 Wi-Fi access-point extras

Extend `wifi set <ident>` with:

```
--wmm on|off              -> AccessPoint[Alias=".."]/WMMEnable
--uapsd on|off            -> AccessPoint[Alias=".."]/UAPSDEnable
--direct-multicast on|off -> AccessPoint[Alias=".."]/DirectMulticast
```

MAC filtering:

```
sagemcom wifi mac-filter show <ap>                              # read mode + addresses
sagemcom wifi mac-filter set <ap> --mode disabled|blacklist|whitelist
        [--add MAC ...] [--remove MAC ...] [--clear]
```

`<ap>` accepts an access-point alias or a network identifier (resolved like `wifi show`). `--mode`
is case-insensitive and written as `DISABLED`, `BLACKLIST` or `WHITELIST`; MACs are validated and
normalised to lower-case colon form using the existing `MAC_OCTETS`/`MAC_OCTET_DIGITS` helpers;
`--clear` conflicts with `--add`/`--remove`. The read projection is `mode` + `mac_addresses`.
The write reads the current list and writes the whole updated JSON string array with `setValue` on
`MACAddresses`; no `deleteChild` or `--yes` is used.

### 4.3 Wi-Fi radio advanced settings

Keep `wifi radios` (14-key parity projection) unchanged. Add:

```
sagemcom wifi radio-advanced <radio>                            # read the §2.3 leaves
```

Extend `wifi radio-set <radio>` with:

```
--auto-channel-refresh N     --extension-channel auto|above|below
--guard-interval <enum>      --beacon-period N       --dtim-period N
--frag-threshold N           --rts-threshold N       --retry-limit N
--long-retry-limit N         --preamble short|long|auto
--packet-aggregation on|off  --mcs N
```

Read projection (JSON keys): `auto_channel_refresh_period`, `extension_channel`, `guard_interval`,
`beacon_period`, `dtim_period`, `fragmentation_threshold`, `rts_threshold`, `retry_limit`,
`long_retry_limit`, `preamble_type`, `packet_aggregation_enable`, `mcs`.

Enum validation follows the fixture (`ExtensionChannel`: `auto`/`above`/`below` map to
`AUTO`/`ABOVECONTROLCHANNEL`/`BELOWCONTROLCHANNEL`; `GuardInterval` accepts the nine fixture
values case-insensitively; `PreambleType` accepts `short`/`long`/`auto` and writes the uppercase
wire value). Numeric options validate as `u32` except `--mcs`, which is signed and accepts `-1`;
an invalid value exits 2 before sending.

### 4.4 Host controls

```
sagemcom host block <ident> --hours N       # required u32; set UnblockHoursCount = N
sagemcom host unblock <ident>               # set UnblockHoursCount = 0
sagemcom host hide <ident>                  # set Hidden = true
sagemcom host unhide <ident>                # set Hidden = false
```

The identifier resolves to the host uid (uid, MAC, IP, friendly name or host name). The commands
document and write only the named leaf and make no behavioral claim beyond it; `--hours` is
required and must be a `u32` (a negative value exits 2). `host show` remains the raw host object,
which already carries `UnblockHoursCount`, `BlacklistStatus` and `Hidden`; no projection change was
needed.

### 4.5 Firewall extras

```
sagemcom firewall set [--port-scan-detection on|off] [--block-fragmented on|off]
```

Actions: `Device/Firewall/PortScanDetection`, `Device/Firewall/BlockFragmentedIPPackets`. At least
one option is required.

### 4.6 Time / NTP

Do **not** reshape the existing flat `time` command (read). Add the `time set` write subcommand:

```
sagemcom time set [--enable|--disable] [--server N HOST]...
        [--timezone POSIX_TZ] [--sync-interval N]
```

`--server` is repeatable (`N` 1 to 5, non-empty `HOST`, no duplicate number; actions are sorted by
server number); out-of-range numbers, an empty host, a duplicate or an odd pair exit 2.
Actions: `Device/Time/Enable`, `Device/Time/NTPServer<N>`, `Device/Time/LocalTimeZone`,
`Device/Time/NTPSyncInterval`.

### 4.7 DNS resolver config

```
sagemcom dns                                  # existing read; adds forwardings[]
sagemcom dns set [--relay-enable|--relay-disable]
        [--client-enable|--client-disable] [--cache-size N]
        [--forward-uid UID [--forward-server IP]
         [--forward-enable|--forward-disable]]
        [--forward-remove UID [--yes]]
```

The `dns` read keeps `hostnames`, `local_domains`, `servers` and `relay` and adds the additive
`forwardings` field: `[{uid, server, enable}]` from `Relay/Forwardings/Forwarding`.
Actions: `Device/DNS/Relay/Enable`, `Device/DNS/Relay/CacheSize`, `Device/DNS/Client/Enable`,
`Device/DNS/Relay/Forwardings/Forwarding[@uid="<uid>"]/DNSServer|Enable`. `--forward-server` is
trimmed and must be 1 to 45 characters; `--forward-enable`/`--forward-disable` require
`--forward-uid`. `--forward-remove UID` sends `deleteChild` on the forwarding node and requires
`--yes` unless `--dry-run`; adding a forwarding entry is not part of this release. Document clearly
that this changes the router's resolver, distinct from `dhcp set --dns`.

---

## 5. Implementation plan (phases)

Conventions: Rust 2024, `#![forbid(unsafe_code)]`, no `unwrap`/`expect`/`panic` in library code.
Tests under `cargo nextest` profiles `-P unit`, `-P integration`, `-P functional`; coverage gate
≥90% line **and** branch (`scripts/validate-rust.sh`); clippy/fmt/rustdoc `-D warnings`. All phases
are implemented in v1.4.0; the command names below are the final shapes.

### Phase 0 — Validate write mechanics + fixtures (spike, read-only on live)
- **0.1** Capture `describe` output (value/type/writable/kind/enum/restrictions/default) for every
  leaf in §2 into `fixtures/describe-additional.json`; the new numeric leaves carry no numeric
  min/max restrictions in the fixture.
- **0.2** Confirm list-node write mechanics against a fake modem and `--dry-run`:
  `MACFiltering/MACAddresses` writes the whole JSON string array with `setValue`; existing
  `Relay/Forwardings/Forwarding[@uid=...]` leaves use `setValue` and `--forward-remove` uses
  `deleteChild`; adding forwarding entries is not implemented. No live write was performed.
- **0.3** Confirm `UnblockHoursCount` semantics from the fixture: `uint32`, writable, default `0`,
  no description text; `BlacklistStatus` is a read-only boolean. The commands write only the leaf
  and make no behavioral claim; no host was blocked live.
- **0.4** Exit: fixture JSON exists for every new command; list-write mechanics documented.

### Phase 1 — Band steering (P1)
- **1.1** `cli.rs`: add `wifi steering show` and `wifi steering set` (clap defs + help text noting
  `status` lag and no reboot).
- **1.2** `commands.rs`: `band_steering_row` read projection + `band_steering_set_actions()` building
  `setValue` actions; `--dry-run`; `u32`/on-off validation.
- **1.3** Unit tests: action builder (each flag → xpath/value), read projection, validation errors.
- **1.4** Functional test against the in-process fake modem: read round-trip + write/dry-run.
- **1.5** Docs: README command surface, `sagemcom commands`/help, PARITY extensions note.
- **1.6** Exit: steering unit + functional tests green; 90% cover.

### Phase 2 — Wi-Fi AP extras + MAC filtering
- **2.1** Extend `WifiSetOptions` + `wifi_set_actions()` with `--wmm/--uapsd/--direct-multicast`.
- **2.2** Add `wifi mac-filter show` / `wifi mac-filter set` (mode enum + normalised list ops;
  whole-array `setValue`, no `deleteChild`).
- **2.3** Unit + functional tests; docs.

### Phase 3 — Wi-Fi radio advanced
- **3.1** Add `wifi radio-advanced` read projection (`radio_advanced_row`).
- **3.2** Extend `radio_set_actions()` with the §2.3 flags + enum/`u32`/`i32` validation.
- **3.3** Unit + functional tests; docs.

### Phase 4 — Host + firewall extras
- **4.1** `host block` (`--hours` required `u32`)/`unblock`/`hide`/`unhide` actions; `host show`
  stays the raw host object and keeps the control fields.
- **4.2** `firewall set --port-scan-detection/--block-fragmented`.
- **4.3** Unit + functional tests; docs.

### Phase 5 — Time + DNS config
- **5.1** `time set` (keep the `time` read unchanged; no separate `ntp` group).
- **5.2** `dns` read additive `forwardings`; `dns set` with existing-forwarding leaves and
  `--forward-remove` (`deleteChild`, `--yes` unless `--dry-run`).
- **5.3** Unit + functional tests; docs.

### Phase 6 — Parity, docs, quality gate
- **6.1** PARITY.md: add an "Extensions (beyond oracle)" section; do not break existing oracle rows
  or totals.
- **6.2** README command surface updated; `docs/source-inventory.md` §E xpath references.
- **6.3** Exit: `bash scripts/validate-rust.sh` all `ok:`; `cargo nextest run -P unit|integration|functional --locked` green.

---

## 6. Critical files

- `crates/sagemcom-cli/src/cli.rs` — clap command/option definitions.
- `crates/sagemcom-cli/src/commands.rs` — handlers, `*_set_actions()` builders, read projections.
- `crates/sagemcom-cli/src/cli/tests.rs`, `commands/tests.rs` — unit tests.
- `crates/sagemcom-cli/tests/` (functional) + `fixtures/` — fake-modem round-trips and describe fixtures.
- `docs/PARITY.md`, `docs/source-inventory.md`, `README.md` — parity ledger, xpath facts, command docs.

---

## 7. Compatibility & parity

- Existing 70-command oracle parity stays green; new commands and flags are **extensions** (not in
  `python-sagemcom-api`/`saltrouter-cli`), documented under the "Extensions (beyond oracle)" section
  of `PARITY.md`. Oracle rows and totals stay unchanged.
- Existing output shapes stay unchanged (`wifi radios` 14 keys, `firewall show`, `host show` raw
  object, `time` read); the only additive field is `forwardings` on the `dns` read. New flags are
  additive on `wifi set` and `wifi radio-set`; no existing oracle command signature changes.
- Writes are idempotent `setValue`, previewed by `--dry-run`; all are non-destructive except
  `dns set --forward-remove`, which sends `deleteChild` and requires `--yes` unless `--dry-run`.
  No new reboot, factory-reset or password command is added, and no live write or reboot was
  performed in testing.

---

## 8. Verification

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --doc --locked
cargo nextest run -P unit --locked
cargo nextest run -P integration --locked
cargo nextest run -P functional --locked
bash scripts/validate-rust.sh        # gitleaks, clippy, doc, coverage ≥90% line+branch, deny, audit, machete, fixtures
```

Live smoke (read-only + `--dry-run` only, against `192.168.2.1`; no live writes or reboots):

```bash
sagemcom wifi steering show
sagemcom wifi steering set --enable --dry-run
sagemcom wifi mac-filter show PRIV0
sagemcom wifi mac-filter set PRIV0 --mode whitelist --dry-run
sagemcom wifi radio-advanced RADIO5G
sagemcom wifi radio-set RADIO5G --guard-interval AUTO --dry-run
sagemcom time set --enable --dry-run
sagemcom dns
sagemcom dns set --forward-remove 1 --dry-run
```

All gates and smoke commands must exit 0. No smoke command performs a live write; every write is
previewed with `--dry-run` (and `dns set --forward-remove --dry-run` needs no `--yes`).

---

## 9. Rollback

- **Code:** revert the feature commits; no existing oracle command signature changes, so no
  migration. `dns` loses its additive `forwardings` field and the extension commands disappear.
- **Modem:** no live writes were performed during v1.4.0 implementation, so there is no new modem
  state to roll back. Any future write is reversible by restoring the prior value (captured in §2
  and the describe fixture). Band steering, set on the live modem 2026-12-14, is restored with:
  `sagemcom set "Device/WiFi/BandSteering/Enable" false`.
- **Only destructive path:** `dns set --forward-remove` sends `deleteChild` and requires `--yes`
  unless `--dry-run`; restoring a removed forwarding entry requires the operator to re-add it
  outside this release (adding a forwarding entry is not implemented).
- **No destructive modem state:** never `system reboot`, `factory-reset`, `password`, `delete`, or
  `batch` during implementation or testing; no live writes or reboots were performed.

---

## 10. Decisions resolved in Phase 0 (2026-12-15)

1. **Band steering command naming:** `sagemcom wifi steering show` and
   `sagemcom wifi steering set ...` (subcommand group).
2. **`MACFiltering/MACAddresses` write path:** the describe fixture
   (`fixtures/describe-additional.json`) records it as `type: "list"`, `writable: true`, captured
   value `<node>`, with no child element name exposed. Mechanics chosen and implemented: read the
   current list and write the whole updated JSON string array with `setValue` on the list xpath.
   No `deleteChild`/`--yes` needed. The action wire shape is tested against the fake modem only;
   no live write is performed.
3. **`UnblockHoursCount` semantics:** describe exposes `uint32`, writable, default `0`, with no
   description text; `BlacklistStatus` is a read-only boolean. The commands document only the leaf
   they write (`host block --hours N` with required `--hours` writes `N`, `host unblock` writes
   `0`, `host hide`/`unhide` write `Hidden`) and make no behavioral claim beyond the leaf name.
4. **NTP commands:** extend the existing group with `sagemcom time set ...`; keep the `time` read
   unchanged. No separate `ntp` group.
5. **DNS forwarders:** `sagemcom dns` read adds an additive `forwardings` projection (`uid`,
   `server`, `enable`). `sagemcom dns set` edits existing forwarding leaves with `setValue`;
   `--forward-remove UID` uses `deleteChild` on `Forwarding[@uid="<uid>"]` and requires `--yes`
   unless `--dry-run`. Adding a forwarding entry is not part of this release.
6. **Parity policy:** new commands are documented under an "Extensions (beyond oracle)" section of
   `PARITY.md`; existing oracle rows and totals stay unchanged.
7. **Write safety:** no live writes or reboots were performed. The verified surfaces come from the
   read-only describe fixture and fake-modem tests, with `--dry-run` previews; no new reboot,
   factory-reset or password command exists. The only destructive write is `--forward-remove`
   (`deleteChild`), gated by `--yes` unless `--dry-run`.

### Fixture capture

`fixtures/describe-additional.json` records the read-only `sagemcom describe` output for all 46
leaves in §2 across `band_steering`, `access_point`, `radio`, `host`, `firewall`, `time` and `dns`.
XPath predicates for aliased lists require quotes: `Radio[Alias="RADIO2G4"]`,
`AccessPoint[Alias="PRIV0"]`, `Host[@uid="1"]` and `Forwarding[@uid="1"]`. The fixture records type,
writable, kind, enum/restrictions, default and the current value; no writes were performed.
`docs/source-inventory.md` §E mirrors the xpath references.
