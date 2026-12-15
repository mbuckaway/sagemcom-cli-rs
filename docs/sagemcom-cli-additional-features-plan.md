# sagemcom-cli-rs — Additional Modem Controls: Detailed Plan

**Date:** 2026-12-14
**Target repo:** `mbuckaway/sagemcom-cli-rs`
**Live device used for evidence:** Sagemcom FAST 5689 (`SagemcomFast5689_Bell`, fw `2.14.1`,
`RouterName VIRGIN945`, XGS-PON / `WAN Type XGSPON`, ONT serial `SMBS032C8FA0`), at `192.168.2.1`.

**Goal:** give the `sagemcom` CLI first-class read/write commands for the additional modem features
that are settable through the raw XMO XPath tree but are not covered by the current 70-command
surface. Every feature below must be readable **and** settable by the CLI (with `--dry-run`),
validated, tested, and documented.

**Already done on the live modem (2026-12-14):**
`sagemcom set "Device/WiFi/BandSteering/Enable" true` succeeded.
Read-back: `enable: true`, `status: "DISABLED"` (see note in §4.1 — the status field lags until the
Wi-Fi stack reloads the setting).

---

## 1. Scope

**In scope:** read + write CLI commands (plus tests, docs, parity notes) for the verified writable
leaves in §2.

**Out of scope / explicitly removed from the candidate list:** see §3. No destructive leaves are
added (no reboot/factory-reset/password/delete). No change to existing command output shapes.

---

## 2. Verified capability inventory (evidence: `sagemcom describe` / `sagemcom get`)

All rows below returned `writable: true` from `sagemcom describe` unless marked read-only.
Types/enums/defaults are as returned by the router.

### 2.1 Band steering — `Device/WiFi/BandSteering`

| Leaf (relative to `Device/WiFi/BandSteering/`) | Type | Current | Restrictions/default | CLI today |
|---|---|---|---|---|
| `Enable` | boolean | `true` (set today; default `false`) | writable, kind `config` | **none** |
| `Status` | string | `DISABLED` | **read-only** | **none** |
| `BsdParameters/BsdScheme` | uint32 | `2` | writable | **none** |
| `BsdParameters/BSSTransition` | boolean | `true` | writable, default `false` | **none** |
| `BsdParameters/LegacyBandSteering` | boolean | `true` | writable, default `false` | **none** |
| `BsdParameters/BounceDetection/WindowTime` | uint32 | `180` | writable | **none** |
| `BsdParameters/BounceDetection/Counts` | uint32 | `2` | writable | **none** |
| `BsdParameters/BounceDetection/DwellTime` | uint32 | `1800` | writable | **none** |
| `BsdParameters/PhyRate` | uint32 | `0` | writable | **none** |
| `BsdParameters/AirtimeSlowestLink` | uint32 | `0` | writable | **none** |
| `BsdParameters/MessageLevelDebug` | boolean | `false` | writable, default `false` | **none** |

### 2.2 Wi-Fi access-point extras — `Device/WiFi/AccessPoints/AccessPoint[Alias=<ap>]`

`wifi set` already covers SSID, password, security mode, enable, hidden
(`SSIDAdvertisementEnabled`), isolation (`IsolationEnable`), and WPS. These are **missing**:

| Leaf | Type | Current (`PRIV0`) | Restrictions | CLI today |
|---|---|---|---|---|
| `WMMEnable` | boolean | `true` | writable | **none** |
| `UAPSDEnable` | boolean | `true` | writable | **none** |
| `DirectMulticast` | boolean | `true` | writable | **none** |
| `MACFiltering/Mode` | int32 | `DISABLED` | enum `DISABLED`, `BLACKLIST`, `WHITELIST` | **none** |
| `MACFiltering/MACAddresses` | list | empty | writable | **none** |

### 2.3 Wi-Fi radio advanced settings — `Device/WiFi/Radios/Radio[Alias=<radio>]`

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
| `UnblockHoursCount` | uint32 | `0` | writable | **none** |
| `Hidden` | boolean | `false` | writable | **none** |
| `BlacklistStatus` | boolean | `false` | **read-only** (state of the block timer) | exposed via `host show` JSON only |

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
| `NTPServer1` … `NTPServer5` | string | `time.nrc.ca`, `1.ca.pool.ntp.org`, `time.chu.nrc.ca`, `""`, `""` | **none** |
| `LocalTimeZone` | string | `EST5EDT,M3.2.0,M11.1.0` | **none** |
| `NTPSyncInterval` | uint32 | `1` | **none** |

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
| `Device/WiFi/BandSteering/Status`, radio `stats`/RMON, `NeighboringWiFiDiagnostic` | Read-only/diagnostic, no setter (Status is surfaced on the band-steering read command). |
| `Host/BlacklistStatus` | Read-only derived state; controlled through `UnblockHoursCount`. |
| Already covered by existing CLI | LEDs, UPnP, port forwarding, DMZ, DDNS, DHCP pool/reservations, firewall level/ping, Wi-Fi SSID/password/security/enable/hidden/isolation/WPS, radio channel/bandwidth/power/enable, host rename/set-type/forget, `time` read, `dns` read, `diag *`. No new work. |
| Destructive leaves (`system reboot`, `factory-reset`, `password`, `delete`, `batch`) | Out of scope by policy; no new destructive commands. |

---

## 4. CLI design

Follow existing conventions: read noun (`wifi radios`, `firewall show`), write suffix
`<noun>-set`/`set` (`wifi radio-set`, `dhcp set`), `-o/--output` on every command, `--dry-run` on
every write leaf (prints the action list and sends nothing). None of the new writes are destructive,
so none require `--yes`.

### 4.1 Band steering

```
sagemcom wifi band-steering [-o FMT]                       # read
sagemcom wifi band-steering-set --dry-run                  # preview
sagemcom wifi band-steering-set --enable | --disable
        [--bsd-scheme N] [--bss-transition on|off] [--legacy-band-steering on|off]
        [--bounce-window N] [--bounce-counts N] [--bounce-dwell N]
        [--phy-rate N] [--slowest-link-airtime N] [--debug on|off]
```

Read projection (JSON keys): `enable`, `status`, `bsd_scheme`, `bss_transition`,
`legacy_band_steering`, `bounce_detection{window_time,counts,dwell_time}`, `phy_rate`,
`airtime_slowest_link`, `message_level_debug`.

Write actions: `setValue` on `Device/WiFi/BandSteering/Enable` and
`Device/WiFi/BandSteering/BsdParameters/<Leaf>`.

**Known behaviour (2026-12-14):** after setting `Enable=true`, the read shows `enable: true` but
`status: "DISABLED"`. The read command must present both (`enable` = configured, `status` = runtime)
and the docs should state that `Status` flips after the Wi-Fi stack reloads/reconfigures. Do **not**
reboot the modem to force it in the CLI.

### 4.2 Wi-Fi access-point extras

Extend `wifi set <ident>` with:

```
--wmm on|off              -> AccessPoint[Alias=..]/WMMEnable
--uapsd on|off            -> AccessPoint[Alias=..]/UAPSDEnable
--direct-multicast on|off -> AccessPoint[Alias=..]/DirectMulticast
```

MAC filtering (list leaf — validate write mechanics in Phase 0):

```
sagemcom wifi mac-filter <ap>                                   # read mode + addresses
sagemcom wifi mac-filter-set <ap> --mode disabled|blacklist|whitelist
        [--add MAC ...] [--remove MAC ...] [--clear]
```

Validation: `Mode` enum from the router (`DISABLED|BLACKLIST|WHITELIST`); MACs normalised to
lower-case colon form using the existing `MAC_OCTETS`/`MAC_OCTET_DIGITS` helpers.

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

Enum validation from the router's `describe` enums (§2.3). Numeric ranges: query `describe`
restrictions at implementation time and encode them; reject out-of-range values before sending.

### 4.4 Host controls

```
sagemcom host block <ident> [--hours N]     # set UnblockHoursCount = N (semantics: verify Phase 0)
sagemcom host unblock <ident>               # set UnblockHoursCount = 0
sagemcom host hide <ident> | host unhide <ident>   # set Hidden
```

`host show` should add `UnblockHoursCount`, `BlacklistStatus`, `Hidden` to its projection (verify the
`--raw` path already returns them).

### 4.5 Firewall extras

```
sagemcom firewall set [--port-scan-detection on|off] [--block-fragmented on|off]
```

Actions: `Device/Firewall/PortScanDetection`, `Device/Firewall/BlockFragmentedIPPackets`.

### 4.6 Time / NTP

Do **not** reshape the existing flat `time` command (read). Add an `ntp` group to avoid a breaking
clap change:

```
sagemcom ntp show
sagemcom ntp set [--enable|--disable] [--server <1..5> <host>]... 
        [--timezone <posix-tz>] [--sync-interval N]
```

Actions: `Device/Time/Enable`, `Device/Time/NTPServer<N>`, `Device/Time/LocalTimeZone`,
`Device/Time/NTPSyncInterval`.

### 4.7 DNS resolver config

```
sagemcom dns set [--relay-enable|--relay-disable]
        [--client-enable|--client-disable] [--cache-size N]
sagemcom dns forward-list
sagemcom dns forward-set <uid> [--server IP] [--enable|--disable] [--interface IF]
```

Actions: `Device/DNS/Relay/Enable`, `Device/DNS/Relay/CacheSize`, `Device/DNS/Client/Enable`,
`Device/DNS/Relay/Forwardings/Forwarding[@uid="<uid>"]/DNSServer|Enable|Interface`.
Document clearly that this changes the router's resolver, distinct from `dhcp set --dns`.

---

## 5. Implementation plan (phases)

Conventions: Rust 2024, `#![forbid(unsafe_code)]`, no `unwrap`/`expect`/`panic` in library code.
Tests under `cargo nextest` profiles `-P unit`, `-P integration`, `-P functional`; coverage gate
≥90% line **and** branch (`scripts/validate-rust.sh`); clippy/fmt/rustdoc `-D warnings`.

### Phase 0 — Validate write mechanics + fixtures (spike, read-only on live)
- **0.1** Capture `describe` output (value/type/writable/kind/enum/restrictions/default) for every
  leaf in §2 into a fixture file; check numeric min/max restrictions for the uint32/int32 leaves.
- **0.2** Confirm list-node write mechanics for `MACFiltering/MACAddresses` and
  `Relay/Forwardings` (`addChild`/`deleteChild`/`setValue`) against a fake modem and one `--dry-run`.
- **0.3** Confirm `UnblockHoursCount` semantics (set >0 → observe `BlacklistStatus`); do not leave a
  host blocked after the test.
- **0.4** Exit: fixture JSON exists for every new command; list-write mechanics documented.

### Phase 1 — Band steering (P1)
- **1.1** `cli.rs`: add `wifi band-steering` and `wifi band-steering-set` (clap defs + help text).
- **1.2** `commands.rs`: read projection + `band_steering_set_actions()` building `setValue` actions;
  `--dry-run`; enum/bool validation.
- **1.3** Unit tests: action builder (each flag → xpath/value), read projection, validation errors.
- **1.4** Functional test against the in-process fake modem: read round-trip + write/dry-run.
- **1.5** Docs: README command surface, `sagemcom commands`/help, PARITY extensions note.
- **1.6** Exit: `cargo nextest run -P unit -P functional -E 'test(band_steering)'` green; 90% cover.

### Phase 2 — Wi-Fi AP extras + MAC filtering
- **2.1** Extend `WifiSetOptions` + `wifi_set_actions()` with `--wmm/--uapsd/--direct-multicast`.
- **2.2** Add `wifi mac-filter` / `wifi mac-filter-set` (mode enum + list ops).
- **2.3** Unit + functional tests; docs.

### Phase 3 — Wi-Fi radio advanced
- **3.1** Add `wifi radio-advanced` read projection.
- **3.2** Extend `radio_set_actions()` with the §2.3 flags + enum/range validation.
- **3.3** Unit + functional tests; docs.

### Phase 4 — Host + firewall extras
- **4.1** `host block/unblock/hide/unhide` actions + `host show` projection additions.
- **4.2** `firewall set --port-scan-detection/--block-fragmented`.
- **4.3** Unit + functional tests; docs.

### Phase 5 — NTP + DNS config
- **5.1** `ntp show` / `ntp set`.
- **5.2** `dns set` / `dns forward-list` / `dns forward-set`.
- **5.3** Unit + functional tests; docs.

### Phase 6 — Parity, docs, quality gate
- **6.1** PARITY.md: add an "Extensions (beyond oracle)" section; do not break existing oracle rows.
- **6.2** README command surface updated; `docs/source-inventory.md` xpath references.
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

- Existing 70-command oracle parity stays green; new commands are **extensions** (not in
  `python-sagemcom-api`/`saltrouter-cli`), documented under an "Extensions" section of PARITY.md.
- Do not alter existing output shapes (`wifi radios` 14 keys, `firewall show`, `host show` defaults)
  unless behind an explicit flag; additive fields are acceptable if tests/fixtures are updated.
- Writes are idempotent `setValue`, previewed by `--dry-run`, and non-destructive (no `--yes`).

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

Live smoke (read-only + `--dry-run` only, against `192.168.2.1`):

```bash
sagemcom wifi band-steering
sagemcom wifi band-steering-set --enable --dry-run
sagemcom wifi radio-advanced RADIO5G
sagemcom wifi radio-set RADIO5G --guard-interval AUTO --dry-run
sagemcom ntp show
sagemcom dns forward-list
```

All gates and smoke commands must exit 0.

---

## 9. Rollback

- **Code:** revert the feature commits; no existing command signature changes, so no migration.
- **Modem:** each write is reversible by restoring the prior value (captured in §2). Band steering,
  set 2026-12-14, is restored with:
  `sagemcom set "Device/WiFi/BandSteering/Enable" false`.
- **No destructive modem state:** never `system reboot`, `factory-reset`, `delete`, or `batch`
  during implementation or testing.

---

## 10. Decisions resolved in Phase 0 (2026-12-15)

1. **Band steering command naming:** `sagemcom wifi steering show` and
   `sagemcom wifi steering set ...` (subcommand group).
2. **`MACFiltering/MACAddresses` write path:** the describe fixture
   (`fixtures/describe-additional.json`) records it as `type: "list"`, `writable: true`, current
   value `[]`, with no child element name exposed. Mechanics chosen: read the current list and
   write the whole updated JSON string array with `setValue` on the list xpath. No
   `deleteChild`/`--yes` needed. The action wire shape is tested against the fake modem only; no
   live write is performed.
3. **`UnblockHoursCount` semantics:** describe exposes `uint32`, writable, default `0`, with no
   description text; `BlacklistStatus` is a read-only boolean. The commands document only the leaf
   they write (`host block --hours N` writes `N`, `host unblock` writes `0`) and make no
   behavioral claim beyond the leaf name.
4. **NTP commands:** extend the existing group with `sagemcom time set ...`; keep the `time` read
   unchanged. No separate `ntp` group.
5. **DNS forwarders:** `sagemcom dns` read adds an additive `forwardings` projection (`uid`,
   `server`, `enable`). `sagemcom dns set` edits existing forwarding leaves with `setValue`;
   `--forward-remove UID` uses `deleteChild` on `Forwarding[@uid="<uid>"]` and requires `--yes`
   (guarded method). Adding a forwarding entry is not part of this release.
6. **Parity policy:** new commands are documented under an "Extensions (beyond oracle)" section of
   `PARITY.md`; existing oracle rows stay unchanged.

### Fixture capture

`fixtures/describe-additional.json` records the read-only `sagemcom describe` output for all 46
leaves in §2 across `band_steering`, `access_point`, `radio`, `host`, `firewall`, `time` and `dns`.
XPath predicates for aliased lists require quotes: `Radio[Alias="RADIO2G4"]`,
`AccessPoint[Alias="PRIV0"]` and `Host[@uid="1"]`. The fixture records type, writable, kind,
enum/restrictions, default and the current value; no writes were performed.
