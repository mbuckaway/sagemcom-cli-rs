# Probe 03 — pyhumps acronym and key mapping

| Field | Value |
|---|---|
| Task | RT03 |
| Status | `PASS` |
| Date | 2026-12-06 |
| Oracle | `vendor/python-sagemcom-api` `v1.6.0` @ `3759c4c7c9d17a7d104587655f59173128aa16d1`, `sagemcom_api/client.py:228` |
| Dependency | `pyhumps` 3.8.0 (pinned by `vendor/python-sagemcom-api/uv.lock:1005-1011`) |
| Fixtures | `fixtures/python-sagemcom-api/{device_info,hosts}.json` |
| Decision unblocked | `RFR-28` — parity rows `Device`, `DeviceInfo` (mapping only) |
| Blocking | none |

## 0 Scope and oracle boundary

The oracle calls `humps.decamelize(value)` on the *value* of one action callback
(`client.py:228`), where `value` is `reply.actions[0].callbacks[0].parameters.value`. pyhumps
converts dictionary keys recursively, so every key inside that value—at any nesting depth and
inside objects held by lists—is a rename input. The envelope keys around it (`reply`, `actions`,
`callbacks`, `parameters`, `xpath`, `result`, `error`, `code`, `description`, `uid`, `id`,
`events`, `capability`) are **not** passed through `decamelize` by the oracle; they are probed here
only because the task requires every key in the two fixture files.

The same decamelized keys are then fed to the models through `**kwargs`
(`models.py:65-69`, `models.py:123-127`), so the decamelize output is the only name the model
constructor can match. Where that output differs from a declared field, the field stays unset;
§5.3 records the three `Device` cases this affects.

This probe answers one question only: for each observed wire key, what string does
`pyhumps.decamelize` produce, and therefore which Rust field name needs a `#[serde(rename = …)]`
attribute. It does not decide types, containers, or any parity tier.

## 1 Red step — the exact keys, written before the probe ran

The key list below was produced by a read-only `json.loads` walk (standard library only; pyhumps
was not installed yet and no rename logic ran). Every `dict` key at every depth was collected;
objects reached through lists were walked. Fixture envelope keys are included because the task
requires every key in the file, and are listed as out-of-boundary in §6.1.

Counts observed:

| Set | Keys |
|---|---|
| `device_info.json` (all depths, whole file) | 161 |
| `hosts.json` (all depths, whole file) | 54 |
| shared by both files | 13 |
| union of both files | 202 |
| four required literals not already in the union (`gui_firmware_version`, `guiapi_version`) | 2 |
| **probe inputs (union + 2)** | **204** |
| oracle-boundary keys only (`parameters.value`, for reference) | 124 (`device_info`), 43 (`hosts`) |

The 13 keys shared by both files: `actions`, `Alias`, `callbacks`, `code`, `description`, `error`,
`id`, `parameters`, `reply`, `result`, `uid`, `value`, `xpath`.

### 1.1 The four required literals

```
SNMP
CLID
gui_firmware_version
guiapi_version
```

### 1.2 `device_info.json` — all 161 keys (sorted, case-insensitive)

```
actions
AdditionalHardwareVersion
AdditionalSoftwareVersion
Alias
APIVersion
Architecture
attributes
BackupSoftwareVersion
BackupTimeStamp
BootloaderVersion
BuildDate
callbacks
CallLog
capability
children
CLID
code
commands
config
ConfigBackupRestoreEnable
Country
CPUUsage
CustomerModelName
Date
default-value
Description
description
Destinations
DeviceCategory
DeviceInfo
DiagnosticState
Enable
enum-values
error
EventLog
events
ExternalFirmwareVersion
Features
FileSourceLocation
FileStorageLocation
FirewallLog
FirstConnection
FirstUseDate
flags
FlashMemoryStatus
FlushDeviceLog
Free
FreeMemoryPercentage
GUIAPIVersion
GUIFirmwareVersion
HardwareVersion
has-dynamic-extension
HighAlarmTime
HighAlarmValue
id
input-parameters
interfaces
InternalFirmwareVersion
InternalSource
IPv4Address
KernelSource
LastBackupDate
LastRestoreDate
LastUpdate
list
Load1
Load15
Load5
LoadAverage
Locations
LogData
LoggerCategories
LoggerExcludedCategories
Logging
LogLevel
LogSize
LowAlarmTime
LowAlarmValue
MACAddress
major-version
Manufacturer
ManufacturerOUI
max-length
max-value-inclusive
MaximumSize
MaxTCPWindowSize
MaxTime
MaxValue
MemoryStatus
min-length
min-value-inclusive
minor-version
MinTime
MinValue
Mode
ModelName
ModelNumber
Name
name
Network
NetworkProperties
node
NodesToRestore
parameters
Persistent
PollingInterval
Port
Processes
Processors
ProcessStatus
ProductClass
Protocol
ProvisioningCode
ProxierInfo
ProxyProtocol
RebootCount
RebootStatus
reply
Reset
ResetLogOper
ResetStatus
ResetTime
restrictions
result
RouterName
SerialNumber
Server
SimpleLogs
SNMP
SoftwareVersion
SourceIndex
Sources
SpecVersion
statistic
Status
status
SupportedDataModels
Syslog
SyslogConfig
SystemLog
TCPImplementation
TemperatureSensors
TemperatureStatus
Total
type
uid
UnixStream
UpdateStatus
UpTime
URL
URN
UseForBackupRestore
UserConfigFiles
UUID
Value
value
VendorConfigFiles
VendorLogFiles
Version
xml-child
xpath
```

### 1.3 `hosts.json` — all 54 keys (sorted, case-insensitive)

```
actions
Active
ActiveLastChange
AddressSource
Alias
AssociatedDevice
Blacklisted
BlacklistedAccordingToSchedule
BlacklistedSchedule
BlacklistEnable
BlacklistStatus
callbacks
ClientID
code
description
DetectedDeviceType
DeviceTypeAssociation
DHCPClient
error
Hidden
HostName
Icon
id
InterfaceType
IPAddress
IPv4Addresses
IPv6Addresses
IPv6ClientID
IPv6LeaseDuration
IPv6LeaseStart
IPv6LeaseTimeRemaining
Layer1Interface
Layer3Interface
LeaseDuration
LeaseStart
LeaseTimeRemaining
Options
parameters
PhysAddress
RemoteAssociatedDevice
reply
result
Room
SysfsId
uid
UnblockHoursCount
UserClassID
UserDeviceType
UserFriendlyName
UserHostName
value
VendorClassID
VendorClassIDv6
xpath
```

## 2 Green step — command and environment

The probe ran in a throwaway virtual environment outside the repository. Nothing was installed into
the system Python and nothing was added to the repository:

```sh
python3 -m venv /tmp/re0-rt03-venv
/tmp/re0-rt03-venv/bin/pip install --quiet --disable-pip-version-check 'pyhumps==3.8.0'
/tmp/re0-rt03-venv/bin/pip freeze
```

`pip freeze` printed exactly `pyhumps==3.8.0`; the interpreter was `Python 3.15.2`
(`/tmp/re0-rt03-venv/bin/python`). The version matches the vendor pin: `uv.lock:1005-1011`
resolves `pyhumps` 3.8.0 (sdist sha256
`498026258f7ee1a8e447c2e28526c0bea9407f9a59c03260aee4bd6c04d681a3`). The sheet's
`uv run --project /tmp/oracle-api` form was not needed; the venv above is equivalent and equally
isolated.

The exact command was:

```sh
/tmp/re0-rt03-venv/bin/python /tmp/re0-rt03/probe.py \
  > /tmp/re0-rt03/run1.md 2> /tmp/re0-rt03/run1.meta
```

`probe.py` writes the table to stdout and metadata to stderr:

```python
"""RT03 probe: pinned humps.decamelize over the recorded key set.

stdout: Markdown table rows, sorted case-insensitively, one row per probe input.
stderr: metadata (version, counts, hash).
"""
import hashlib
import json
import sys
from pathlib import Path

import humps

BASE = Path("/Users/mark/src/sagemcom-cli-rs/fixtures/python-sagemcom-api")
LITERALS = ["SNMP", "CLID", "gui_firmware_version", "guiapi_version"]


def walk(node, keys):
    if isinstance(node, dict):
        for k, v in node.items():
            keys.add(k)
            walk(v, keys)
    elif isinstance(node, list):
        for v in node:
            walk(v, keys)


all_keys = set()
for name in ("device_info.json", "hosts.json"):
    walk(json.loads((BASE / name).read_text()), all_keys)
inputs = all_keys | set(LITERALS)
ordered = sorted(inputs, key=lambda k: (k.lower(), k))

rows = ["| `%s` | `%s` |" % (key, humps.decamelize(key)) for key in ordered]
out = "\n".join(rows) + "\n"
sys.stdout.write(out)
print("humps_version=%s" % getattr(humps, "__version__", "unknown"), file=sys.stderr)
print("python=%s" % sys.version.split()[0], file=sys.stderr)
print("probe_inputs=%d" % len(ordered), file=sys.stderr)
print("sha256=%s" % hashlib.sha256(out.encode()).hexdigest(), file=sys.stderr)
```

The sort key is `(key.lower(), key)`, which is total and stable, so a re-run cannot reorder rows.

## 3 Literal output

`/tmp/re0-rt03/run1.md`, stdout, 204 lines, pasted byte for byte:

```text
| `actions` | `actions` |
| `Active` | `active` |
| `ActiveLastChange` | `active_last_change` |
| `AdditionalHardwareVersion` | `additional_hardware_version` |
| `AdditionalSoftwareVersion` | `additional_software_version` |
| `AddressSource` | `address_source` |
| `Alias` | `alias` |
| `APIVersion` | `api_version` |
| `Architecture` | `architecture` |
| `AssociatedDevice` | `associated_device` |
| `attributes` | `attributes` |
| `BackupSoftwareVersion` | `backup_software_version` |
| `BackupTimeStamp` | `backup_time_stamp` |
| `Blacklisted` | `blacklisted` |
| `BlacklistedAccordingToSchedule` | `blacklisted_according_to_schedule` |
| `BlacklistedSchedule` | `blacklisted_schedule` |
| `BlacklistEnable` | `blacklist_enable` |
| `BlacklistStatus` | `blacklist_status` |
| `BootloaderVersion` | `bootloader_version` |
| `BuildDate` | `build_date` |
| `callbacks` | `callbacks` |
| `CallLog` | `call_log` |
| `capability` | `capability` |
| `children` | `children` |
| `CLID` | `CLID` |
| `ClientID` | `client_id` |
| `code` | `code` |
| `commands` | `commands` |
| `config` | `config` |
| `ConfigBackupRestoreEnable` | `config_backup_restore_enable` |
| `Country` | `country` |
| `CPUUsage` | `cpu_usage` |
| `CustomerModelName` | `customer_model_name` |
| `Date` | `date` |
| `default-value` | `default-value` |
| `Description` | `description` |
| `description` | `description` |
| `Destinations` | `destinations` |
| `DetectedDeviceType` | `detected_device_type` |
| `DeviceCategory` | `device_category` |
| `DeviceInfo` | `device_info` |
| `DeviceTypeAssociation` | `device_type_association` |
| `DHCPClient` | `dhcp_client` |
| `DiagnosticState` | `diagnostic_state` |
| `Enable` | `enable` |
| `enum-values` | `enum-values` |
| `error` | `error` |
| `EventLog` | `event_log` |
| `events` | `events` |
| `ExternalFirmwareVersion` | `external_firmware_version` |
| `Features` | `features` |
| `FileSourceLocation` | `file_source_location` |
| `FileStorageLocation` | `file_storage_location` |
| `FirewallLog` | `firewall_log` |
| `FirstConnection` | `first_connection` |
| `FirstUseDate` | `first_use_date` |
| `flags` | `flags` |
| `FlashMemoryStatus` | `flash_memory_status` |
| `FlushDeviceLog` | `flush_device_log` |
| `Free` | `free` |
| `FreeMemoryPercentage` | `free_memory_percentage` |
| `gui_firmware_version` | `gui_firmware_version` |
| `guiapi_version` | `guiapi_version` |
| `GUIAPIVersion` | `guiapi_version` |
| `GUIFirmwareVersion` | `gui_firmware_version` |
| `HardwareVersion` | `hardware_version` |
| `has-dynamic-extension` | `has-dynamic-extension` |
| `Hidden` | `hidden` |
| `HighAlarmTime` | `high_alarm_time` |
| `HighAlarmValue` | `high_alarm_value` |
| `HostName` | `host_name` |
| `Icon` | `icon` |
| `id` | `id` |
| `input-parameters` | `input-parameters` |
| `interfaces` | `interfaces` |
| `InterfaceType` | `interface_type` |
| `InternalFirmwareVersion` | `internal_firmware_version` |
| `InternalSource` | `internal_source` |
| `IPAddress` | `ip_address` |
| `IPv4Address` | `i_pv4_address` |
| `IPv4Addresses` | `i_pv4_addresses` |
| `IPv6Addresses` | `i_pv6_addresses` |
| `IPv6ClientID` | `i_pv6_client_id` |
| `IPv6LeaseDuration` | `i_pv6_lease_duration` |
| `IPv6LeaseStart` | `i_pv6_lease_start` |
| `IPv6LeaseTimeRemaining` | `i_pv6_lease_time_remaining` |
| `KernelSource` | `kernel_source` |
| `LastBackupDate` | `last_backup_date` |
| `LastRestoreDate` | `last_restore_date` |
| `LastUpdate` | `last_update` |
| `Layer1Interface` | `layer1_interface` |
| `Layer3Interface` | `layer3_interface` |
| `LeaseDuration` | `lease_duration` |
| `LeaseStart` | `lease_start` |
| `LeaseTimeRemaining` | `lease_time_remaining` |
| `list` | `list` |
| `Load1` | `load1` |
| `Load15` | `load15` |
| `Load5` | `load5` |
| `LoadAverage` | `load_average` |
| `Locations` | `locations` |
| `LogData` | `log_data` |
| `LoggerCategories` | `logger_categories` |
| `LoggerExcludedCategories` | `logger_excluded_categories` |
| `Logging` | `logging` |
| `LogLevel` | `log_level` |
| `LogSize` | `log_size` |
| `LowAlarmTime` | `low_alarm_time` |
| `LowAlarmValue` | `low_alarm_value` |
| `MACAddress` | `mac_address` |
| `major-version` | `major-version` |
| `Manufacturer` | `manufacturer` |
| `ManufacturerOUI` | `manufacturer_oui` |
| `max-length` | `max-length` |
| `max-value-inclusive` | `max-value-inclusive` |
| `MaximumSize` | `maximum_size` |
| `MaxTCPWindowSize` | `max_tcp_window_size` |
| `MaxTime` | `max_time` |
| `MaxValue` | `max_value` |
| `MemoryStatus` | `memory_status` |
| `min-length` | `min-length` |
| `min-value-inclusive` | `min-value-inclusive` |
| `minor-version` | `minor-version` |
| `MinTime` | `min_time` |
| `MinValue` | `min_value` |
| `Mode` | `mode` |
| `ModelName` | `model_name` |
| `ModelNumber` | `model_number` |
| `Name` | `name` |
| `name` | `name` |
| `Network` | `network` |
| `NetworkProperties` | `network_properties` |
| `node` | `node` |
| `NodesToRestore` | `nodes_to_restore` |
| `Options` | `options` |
| `parameters` | `parameters` |
| `Persistent` | `persistent` |
| `PhysAddress` | `phys_address` |
| `PollingInterval` | `polling_interval` |
| `Port` | `port` |
| `Processes` | `processes` |
| `Processors` | `processors` |
| `ProcessStatus` | `process_status` |
| `ProductClass` | `product_class` |
| `Protocol` | `protocol` |
| `ProvisioningCode` | `provisioning_code` |
| `ProxierInfo` | `proxier_info` |
| `ProxyProtocol` | `proxy_protocol` |
| `RebootCount` | `reboot_count` |
| `RebootStatus` | `reboot_status` |
| `RemoteAssociatedDevice` | `remote_associated_device` |
| `reply` | `reply` |
| `Reset` | `reset` |
| `ResetLogOper` | `reset_log_oper` |
| `ResetStatus` | `reset_status` |
| `ResetTime` | `reset_time` |
| `restrictions` | `restrictions` |
| `result` | `result` |
| `Room` | `room` |
| `RouterName` | `router_name` |
| `SerialNumber` | `serial_number` |
| `Server` | `server` |
| `SimpleLogs` | `simple_logs` |
| `SNMP` | `SNMP` |
| `SoftwareVersion` | `software_version` |
| `SourceIndex` | `source_index` |
| `Sources` | `sources` |
| `SpecVersion` | `spec_version` |
| `statistic` | `statistic` |
| `Status` | `status` |
| `status` | `status` |
| `SupportedDataModels` | `supported_data_models` |
| `SysfsId` | `sysfs_id` |
| `Syslog` | `syslog` |
| `SyslogConfig` | `syslog_config` |
| `SystemLog` | `system_log` |
| `TCPImplementation` | `tcp_implementation` |
| `TemperatureSensors` | `temperature_sensors` |
| `TemperatureStatus` | `temperature_status` |
| `Total` | `total` |
| `type` | `type` |
| `uid` | `uid` |
| `UnblockHoursCount` | `unblock_hours_count` |
| `UnixStream` | `unix_stream` |
| `UpdateStatus` | `update_status` |
| `UpTime` | `up_time` |
| `URL` | `URL` |
| `URN` | `URN` |
| `UseForBackupRestore` | `use_for_backup_restore` |
| `UserClassID` | `user_class_id` |
| `UserConfigFiles` | `user_config_files` |
| `UserDeviceType` | `user_device_type` |
| `UserFriendlyName` | `user_friendly_name` |
| `UserHostName` | `user_host_name` |
| `UUID` | `UUID` |
| `Value` | `value` |
| `value` | `value` |
| `VendorClassID` | `vendor_class_id` |
| `VendorClassIDv6` | `vendor_class_i_dv6` |
| `VendorConfigFiles` | `vendor_config_files` |
| `VendorLogFiles` | `vendor_log_files` |
| `Version` | `version` |
| `xml-child` | `xml-child` |
| `xpath` | `xpath` |
```

stderr of the same run:

```text
humps_version=3.8.0
python=3.15.2
probe_inputs=204
sha256=b860068a9cd84ebea7e5aa7580fac032d0cc638d60de16a8f5d202552b5e55cc
```

## 4 Repeat run and cross-checks

The validate step re-ran the identical command into a second file and compared bytes:

```sh
/tmp/re0-rt03-venv/bin/python /tmp/re0-rt03/probe.py \
  > /tmp/re0-rt03/run2.md 2> /tmp/re0-rt03/run2.meta
sha256sum /tmp/re0-rt03/run1.md /tmp/re0-rt03/run2.md
cmp -s /tmp/re0-rt03/run1.md /tmp/re0-rt03/run2.md && echo "BYTE_IDENTICAL=yes"
```

Literal result:

```text
b860068a9cd84ebea7e5aa7580fac032d0cc638d60de16a8f5d202552b5e55cc  /tmp/re0-rt03/run1.md
b860068a9cd84ebea7e5aa7580fac032d0cc638d60de16a8f5d202552b5e55cc  /tmp/re0-rt03/run2.md
BYTE_IDENTICAL=yes
```

A second script, `verify.py`, checked that the per-key probe predicts the oracle's recursive
dictionary call, that `decamelize` is idempotent on all inputs, that no two keys inside one object
collapse, and which dataclass fields the fixtures actually reach. It loaded the oracle's
`models.py` by path (no package import, no network) and compared against `dataclasses.fields`.
Literal output:

```text
[device_info.json] dict_pairs=242 recursive_equivalence=OK lost_keys_at_any_level=0
[hosts.json] dict_pairs=86 recursive_equivalence=OK lost_keys_at_any_level=0
[global] probe_inputs=204 idempotent=OK
[global] distinct_inputs=204 distinct_outputs=198 outputs_with_more_than_one_input=6
  'description' <- ['Description', 'description']
  'gui_firmware_version' <- ['GUIFirmwareVersion', 'gui_firmware_version']
  'guiapi_version' <- ['GUIAPIVersion', 'guiapi_version']
  'name' <- ['Name', 'name']
  'status' <- ['Status', 'status']
  'value' <- ['Value', 'value']
[per-object] collisions inside one dict (would lose a key):
  none
[DeviceInfo] fields=37 populated_from_fixture=37 never_reached=[]
  decamelize_outputs_not_in_model=['URL', 'URN', 'UUID', 'alias', 'architecture', 'backup_software_version', 'backup_time_stamp', 'call_log', 'config_backup_restore_enable', 'cpu_usage', 'customer_model_name', 'date', 'destinations', 'device_info', 'diagnostic_state', 'enable', 'event_log', 'features', 'file_source_location', 'file_storage_location', 'firewall_log', 'flash_memory_status', 'free', 'free_memory_percentage', 'high_alarm_time', 'high_alarm_value', 'i_pv4_address', 'internal_source', 'kernel_source', 'last_backup_date', 'last_restore_date', 'last_update', 'load1', 'load15', 'load5', 'load_average', 'log_data', 'log_level', 'log_size', 'logger_categories', 'logger_excluded_categories', 'logging', 'low_alarm_time', 'low_alarm_value', 'max_tcp_window_size', 'max_time', 'max_value', 'maximum_size', 'memory_status', 'min_time', 'min_value', 'name', 'network', 'network_properties', 'persistent', 'polling_interval', 'port', 'process_status', 'processes', 'processors', 'protocol', 'proxier_info', 'proxy_protocol', 'reset', 'reset_log_oper', 'reset_time', 'server', 'simple_logs', 'source_index', 'sources', 'status', 'supported_data_models', 'syslog', 'syslog_config', 'system_log', 'tcp_implementation', 'temperature_sensors', 'temperature_status', 'total', 'uid', 'unix_stream', 'use_for_backup_restore', 'user_config_files', 'value', 'vendor_config_files', 'vendor_log_files', 'version']
[Device] fields=37 populated_from_fixture=34 never_reached=['ipv4_addresses', 'ipv6_addresses', 'vendor_class_idv6']
  decamelize_outputs_not_in_model=['i_pv4_addresses', 'i_pv6_addresses', 'i_pv6_client_id', 'i_pv6_lease_duration', 'i_pv6_lease_start', 'i_pv6_lease_time_remaining', 'remote_associated_device', 'sysfs_id', 'vendor_class_i_dv6']
```

Notes on those lines:

- `recursive_equivalence=OK` means `humps.decamelize(dict)` produced, at every dict in the value,
  exactly the per-key outputs in §3. The per-key table is therefore a complete predictor of the
  oracle's recursive call; there is no hidden dict-only rule.
- `lost_keys_at_any_level=0` means no object had two keys decamelize to the same output.
- The 6 duplicate outputs are all across different objects (envelope vs sensor vs flag) except the
  literal pairs `gui_firmware_version`/`gui_firmware_version` and
  `guiapi_version`/`guiapi_version`, which are the same string by construction. No single object
  loses a key.
- `[DeviceInfo] populated 37/37` — every dataclass field is reachable from `device_info.json`.
- `[Device] populated 34/37` — three fields are unreachable; see §5.3 and §6.2.

## 5 Serde rename list for RT39/RT40

Direction, stated once: in serde the attribute argument is the **external** (wire) name. The rust
field name is the pyhumps output (snake_case). Every line below is
`#[serde(rename = "<wire key>")] <pyhumps output>`. The value after `rename =` is never the
snake_case output. All entries are taken from §3, not from memory.

The rule from the task applies as observed: where the wire key already equals its pyhumps output,
no rename is required. Among rows `Device`/`DeviceInfo` that is only `uid` (`SNMP` and `CLID` also
compare equal; see §5.4 for why they still need an attribute in Rust).

### 5.1 `DeviceInfo` — 37 fields, all produced from `device_info.json`

```rust
#[serde(rename = "MACAddress")] mac_address
#[serde(rename = "SerialNumber")] serial_number
#[serde(rename = "Manufacturer")] manufacturer
#[serde(rename = "ModelName")] model_name
#[serde(rename = "ModelNumber")] model_number
#[serde(rename = "SoftwareVersion")] software_version
#[serde(rename = "HardwareVersion")] hardware_version
#[serde(rename = "BootloaderVersion")] bootloader_version
#[serde(rename = "DeviceCategory")] device_category
#[serde(rename = "ManufacturerOUI")] manufacturer_oui
#[serde(rename = "ProductClass")] product_class
#[serde(rename = "Description")] description
#[serde(rename = "AdditionalHardwareVersion")] additional_hardware_version
#[serde(rename = "AdditionalSoftwareVersion")] additional_software_version
#[serde(rename = "ExternalFirmwareVersion")] external_firmware_version
#[serde(rename = "InternalFirmwareVersion")] internal_firmware_version
#[serde(rename = "GUIFirmwareVersion")] gui_firmware_version
#[serde(rename = "GUIAPIVersion")] guiapi_version
#[serde(rename = "ProvisioningCode")] provisioning_code
#[serde(rename = "UpTime")] up_time
#[serde(rename = "FirstUseDate")] first_use_date
#[serde(rename = "Mode")] mode
#[serde(rename = "Country")] country
#[serde(rename = "RebootCount")] reboot_count
#[serde(rename = "NodesToRestore")] nodes_to_restore
#[serde(rename = "RouterName")] router_name
#[serde(rename = "RebootStatus")] reboot_status
#[serde(rename = "ResetStatus")] reset_status
#[serde(rename = "UpdateStatus")] update_status
SNMP    // decamelize equal, but Rust needs: #[serde(rename = "SNMP")] snmp — see §5.4
#[serde(rename = "FirstConnection")] first_connection
#[serde(rename = "BuildDate")] build_date
#[serde(rename = "SpecVersion")] spec_version
CLID    // decamelize equal, but Rust needs: #[serde(rename = "CLID")] clid — see §5.4
#[serde(rename = "FlushDeviceLog")] flush_device_log
#[serde(rename = "Locations")] locations
#[serde(rename = "APIVersion")] api_version
```

### 5.2 `Device` — 37 fields from `hosts.json` (34 produced, 3 in §5.3)

```rust
uid     // decamelize equal: no rename needed
#[serde(rename = "Alias")] alias
#[serde(rename = "PhysAddress")] phys_address
#[serde(rename = "IPAddress")] ip_address
#[serde(rename = "AddressSource")] address_source
#[serde(rename = "DHCPClient")] dhcp_client
#[serde(rename = "LeaseTimeRemaining")] lease_time_remaining
#[serde(rename = "AssociatedDevice")] associated_device
#[serde(rename = "Layer1Interface")] layer1_interface
#[serde(rename = "Layer3Interface")] layer3_interface
#[serde(rename = "VendorClassID")] vendor_class_id
#[serde(rename = "ClientID")] client_id
#[serde(rename = "UserClassID")] user_class_id
#[serde(rename = "HostName")] host_name
#[serde(rename = "Active")] active
#[serde(rename = "LeaseStart")] lease_start
#[serde(rename = "LeaseDuration")] lease_duration
#[serde(rename = "InterfaceType")] interface_type
#[serde(rename = "DetectedDeviceType")] detected_device_type
#[serde(rename = "ActiveLastChange")] active_last_change
#[serde(rename = "UserFriendlyName")] user_friendly_name
#[serde(rename = "UserHostName")] user_host_name
#[serde(rename = "UserDeviceType")] user_device_type
#[serde(rename = "Icon")] icon
#[serde(rename = "Room")] room
#[serde(rename = "BlacklistEnable")] blacklist_enable
#[serde(rename = "Blacklisted")] blacklisted
#[serde(rename = "UnblockHoursCount")] unblock_hours_count
#[serde(rename = "BlacklistStatus")] blacklist_status
#[serde(rename = "BlacklistedAccordingToSchedule")] blacklisted_according_to_schedule
#[serde(rename = "BlacklistedSchedule")] blacklisted_schedule
#[serde(rename = "Hidden")] hidden
#[serde(rename = "Options")] options
#[serde(rename = "DeviceTypeAssociation")] device_type_association
```

### 5.3 The three `Device` fields the probe cannot route

These are the only model rows where the probe observes a wire key but no dataclass field receives
it. The wire key and the pyhumps output are both fixed by §3; what is *not* settled is whether
RT39/RT40 reproduces the oracle's silent drop or restores the evident intent. Recorded as dropped
in §6.2.

| wire key | pyhumps output | Python model field | observed status |
|---|---|---|---|
| `IPv4Addresses` | `i_pv4_addresses` | `ipv4_addresses` | never populated by the oracle |
| `IPv6Addresses` | `i_pv6_addresses` | `ipv6_addresses` | never populated by the oracle |
| `VendorClassIDv6` | `vendor_class_i_dv6` | `vendor_class_idv6` | never populated by the oracle |

### 5.4 Two consequences that are not spelling

- `SNMP` and `CLID` are **not** changed by pyhumps 3.8.0. A rust field literally named `SNMP` or
  `CLID` would trip `non_snake_case`, which the workspace lint table denies through `-D warnings`.
  RT39/RT40 must therefore write `#[serde(rename = "SNMP")] snmp` and
  `#[serde(rename = "CLID")] clid`, even though the decamelize comparison says "no rename". This
  is a Rust naming rule, not a pyhumps result.
- `#[serde(rename_all = "PascalCase")]` is not a valid shortcut: it would spell `MacAddress`,
  `GuiFirmwareVersion`, `ApiVersion`, `Snmp`, `Clid`, none of which appear in §3. Per-field
  renames are required. This follows from serde's `PascalCase` definition, not from the probe; it
  is recorded so the shortcut is not attempted.

## 6 Dropped keys

### 6.1 Dropped by the oracle, outside rows `Device`/`DeviceInfo`

Every key seen in §3 that has no dataclass field on `Device` or `DeviceInfo` is dropped by the
oracle itself: `models.py`'s `__init__` only sets attributes whose name is in
`dataclasses.fields` (`models.py:65-69`, `models.py:123-127`). That covers the envelope
(`reply`, `actions`, `callbacks`, `parameters`, `xpath`, `result`, `error`, `code`, `description`,
`uid`, `id`, `events`), the whole `capability` block, every nested child container
(`MemoryStatus`, `ProcessStatus`, `TemperatureStatus`, `Logging`, `FlashMemoryStatus`,
`SimpleLogs`, `ProxierInfo`, `NetworkProperties`, `VendorConfigFiles`, `VendorLogFiles`,
`Processors`, `SupportedDataModels`, `Locations`, `UserConfigFiles`), and the hosts keys with no
dataclass field at all (`RemoteAssociatedDevice`, `SysfsId`, `IPv6LeaseStart`, `IPv6LeaseDuration`,
`IPv6LeaseTimeRemaining`, `IPv6ClientID`).

Reason: no field exists on the two parity rows. These keys are dropped from the rename list, not
from this record — §3 keeps their observed mapping in case a later task models a child object.

### 6.2 Dropped from the rename list because the probe cannot settle the intent

`ipv4_addresses`, `ipv6_addresses`, `vendor_class_idv6` (§5.3).

Reason: pyhumps 3.8.0 splits the leading acronym run (`i_pv4_addresses`, `i_pv6_addresses`,
`vendor_class_i_dv6`), while the dataclass fields keep the spelling `ipv4_addresses`,
`ipv6_addresses`, `vendor_class_idv6`. Because `**kwargs` matches names exactly, the oracle's
`Device` model never fills these three fields from these fixtures. The probe fixes the wire key and
the pyhumps output; it cannot decide whether RT39/RT40 should reproduce that latent oracle defect
or restore the field the model clearly intended. That is a modelling decision owned by RT39/RT40,
so RT03 neither picks it nor blocks on it.

### 6.3 No key was dropped for ambiguity

The six multi-input outputs in §4 are all across different objects, and no single object contained
two keys with the same decamelize output. Per-struct renames are therefore unambiguous.

## 7 Decision unblocked and status

- Decision unblocked: `RFR-28` — parity rows `Device` and `DeviceInfo`, mapping only. RT39/RT40 can
  write the serde attributes from §5 without re-running pyhumps.
- `R-4` (pyhumps acronyms map unexpectedly) is answered: `SNMP` and `CLID` pass through unchanged;
  `GUIFirmwareVersion` → `gui_firmware_version` and `GUIAPIVersion` → `guiapi_version` match the
  model names; the unexpected cases are the `IPv*`/`IDv6` splits in §5.3.
- Probe result: `PASS`. `Blocking: none`.
- No credential appears in this record: only key names are quoted; no fixture value (serial, MAC,
  address, host name) is reproduced. No fixture was modified or deleted.
- Repository effect: this file only. `docs/spikes/00-index.md` was not edited.

## 8 Repository state after the probe

`git status --porcelain` at the branch head when this record was written:

```text
 M docs/spikes/00-index.md
?? docs/spikes/01-toolchain.md
?? docs/spikes/02-axum-uds.md
?? docs/spikes/03-pyhumps.md
?? docs/spikes/04-floats.md
?? docs/spikes/05-xpaths-provenance.md
?? docs/spikes/06-reboot-dry-run.md
```

This task created exactly one path: `docs/spikes/03-pyhumps.md`. The other entries belong to the
other RE0 probe tasks writing concurrently on the same topic branch; `00-index.md` was already
modified and `01-toolchain.md` already present before this task started, and neither was touched
here. Nothing was committed. Both vendor trees were verified clean after the probe:

```text
git -C vendor/python-sagemcom-api status --porcelain   → empty
git -C vendor/saltrouter-cli    status --porcelain     → empty
```
