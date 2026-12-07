#!/usr/bin/env python3
#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Emit the pinned oracle model assertions from the committed fixtures.

Oracle: python-sagemcom-api v1.6.0 = 3759c4c7c9d17a7d104587655f59173128aa16d1
Source: sagemcom_api/models.py:11-127 (RT45)
Command: vendor/python-sagemcom-api/.venv/bin/python scripts/model-fixtures.py

The script loads the vendored `models.py` by path (no package import), walks
the two committed reply fixtures with the pinned `humps.decamelize`, builds the
oracle `DeviceInfo` and `Device` objects with `**kwargs`, and writes the values
the Rust models must reproduce to `fixtures/model-assertions.json`.

The output is deterministic: the fixtures, the walker and the dataclasses are
fixed, and the field lists below are written in a stable order.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path
from types import ModuleType

ROOT = Path(__file__).resolve().parent.parent
VENDOR = ROOT / "vendor" / "python-sagemcom-api"
MODELS_PATH = VENDOR / "sagemcom_api" / "models.py"
FIXTURES_DIR = ROOT / "fixtures" / "python-sagemcom-api"
OUTPUT_PATH = ROOT / "fixtures" / "model-assertions.json"

ORACLE = (
    "python-sagemcom-api v1.6.0 = 3759c4c7c9d17a7d104587655f59173128aa16d1"
)
COMMAND = (
    "vendor/python-sagemcom-api/.venv/bin/python scripts/model-fixtures.py"
)

DEVICE_INFO_FIELDS = (
    "mac_address",
    "serial_number",
    "model_name",
    "model_number",
    "product_class",
    "software_version",
    "hardware_version",
    "gui_firmware_version",
    "guiapi_version",
    "snmp",
    "clid",
    "up_time",
    "reboot_count",
)

HOST_FIELDS = (
    "uid",
    "alias",
    "phys_address",
    "ip_address",
    "host_name",
    "user_host_name",
    "active",
    "interface_type",
    "detected_device_type",
)

# `DeviceInfo` spells these two dataclass fields in upper case, and
# `humps.decamelize` leaves the wire keys `SNMP` and `CLID` unchanged.
ORACLE_FIELD_NAMES = {"snmp": "SNMP", "clid": "CLID"}


def load_models() -> ModuleType:
    """Load the vendored `models.py` by path, not as a package import."""
    spec = importlib.util.spec_from_file_location("oracle_models", MODELS_PATH)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load the oracle models: {MODELS_PATH}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def load_fixture(name: str) -> dict:
    """Load one committed reply fixture from the oracle fixture directory."""
    with (FIXTURES_DIR / name).open(encoding="utf-8") as handle:
        return json.load(handle)


def callback_value(reply: dict) -> object:
    """Return the first action callback's `parameters.value`."""
    return reply["reply"]["actions"][0]["callbacks"][0]["parameters"]["value"]


def json_safe(value: object) -> object:
    """Return a JSON-serialisable value; stringify any other type."""
    if value is None or isinstance(value, (str, bool, int, float)):
        return value
    return str(value)


def device_info_assertions(
    humps: ModuleType, models: ModuleType, reply: dict
) -> dict:
    """Build the oracle `DeviceInfo` and read the asserted fields."""
    walked = humps.decamelize(callback_value(reply)["DeviceInfo"])
    info = models.DeviceInfo(**walked)
    assertions = {
        field: json_safe(getattr(info, ORACLE_FIELD_NAMES.get(field, field)))
        for field in DEVICE_INFO_FIELDS
    }
    assertions["id"] = json_safe(info.id)
    return assertions


def host_assertions(
    humps: ModuleType, models: ModuleType, reply: dict
) -> list[dict]:
    """Build one oracle `Device` per host and read the asserted fields."""
    hosts = []
    for raw_host in callback_value(reply):
        device = models.Device(**humps.decamelize(raw_host))
        host = {
            field: json_safe(getattr(device, field)) for field in HOST_FIELDS
        }
        host["id"] = json_safe(device.id)
        host["name"] = json_safe(device.name)
        hosts.append(host)
    return hosts


def main() -> int:
    """Write the model assertions and report the output path."""
    humps = importlib.import_module("humps")
    models = load_models()
    payload = {
        "oracle": ORACLE,
        "command": COMMAND,
        "device_info": device_info_assertions(
            humps, models, load_fixture("device_info.json")
        ),
        "hosts": host_assertions(humps, models, load_fixture("hosts.json")),
    }
    text = json.dumps(payload, indent=2) + "\n"
    OUTPUT_PATH.write_text(text, encoding="utf-8")
    print(f"wrote {OUTPUT_PATH.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
