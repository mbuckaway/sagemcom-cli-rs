#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Render configuration templates with ``@@KEY@@`` placeholders.

The renderer is deliberately small: it replaces each placeholder with a
provided value and raises when a value is missing. There is no template
language and no third-party dependency.
"""

from __future__ import annotations

import re
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Collection, Mapping

_PLACEHOLDER = re.compile(r"@@([A-Z0-9_]+)@@")


class TemplateError(RuntimeError):
    """Raised when a template placeholder has no value."""

    def __init__(self, keys: Collection[str]) -> None:
        """Record the missing placeholder names."""
        self.keys = tuple(sorted(keys))
        super().__init__("Missing template value(s): " + ", ".join(self.keys))


def render(template: str, values: Mapping[str, str]) -> str:
    """Render a template by replacing each ``@@KEY@@`` placeholder.

    Args:
        template: Template text that may contain ``@@KEY@@`` placeholders.
        values: Values keyed by placeholder name.

    Returns:
        The template text with every placeholder replaced.

    Raises:
        TemplateError: If a placeholder has no value.

    """
    keys = {match.group(1) for match in _PLACEHOLDER.finditer(template)}
    missing = sorted(keys - set(values))
    if missing:
        raise TemplateError(missing)
    rendered = template
    for key in sorted(keys):
        rendered = rendered.replace(f"@@{key}@@", values[key])
    return rendered
