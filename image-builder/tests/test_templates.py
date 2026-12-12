#
# Copyright (c) 2026 Mark Buckaway. All rights reserved.
# Licensed under the MIT license. See LICENSE file in the project root for
# full text.
"""Unit tests for the ``@@KEY@@`` template renderer."""

import re
from pathlib import Path

import pytest

from orangepi_image import templates

FIXTURES = Path(__file__).parent / "fixtures"


def _fixture(name: str) -> str:
    """Return the text of a template fixture."""
    return (FIXTURES / name).read_text()


def test_render_single_placeholder_returns_value() -> None:
    """A single placeholder is replaced with its value."""
    assert templates.render(_fixture("hostname.tmpl"), {"HOSTNAME": "adguard"}) == (
        "hostname=adguard\n"
    )


def test_render_repeated_placeholder_returns_every_value() -> None:
    """Every occurrence of a repeated placeholder is replaced."""
    assert templates.render(_fixture("repeat.tmpl"), {"A": "x", "B": "y"}) == "x/y/x\n"


def test_render_plain_template_returns_unchanged() -> None:
    """Text without placeholders is returned unchanged."""
    assert templates.render(_fixture("plain.tmpl"), {}) == "no placeholders here\n"


def test_render_empty_template_returns_empty() -> None:
    """An empty template renders to an empty string."""
    assert templates.render(_fixture("empty.tmpl"), {"A": "x"}) == ""


def test_render_extra_values_are_ignored() -> None:
    """Values that do not occur in the template are ignored."""
    assert templates.render("@@A@@", {"A": "x", "B": "y"}) == "x"


def test_render_value_placeholder_is_not_rendered_again() -> None:
    """A placeholder introduced by a value stays literal."""
    assert templates.render("@@A@@", {"A": "@@B@@", "B": "x"}) == "@@B@@"


def test_render_missing_placeholder_raises_template_error() -> None:
    """A missing placeholder value raises an error that names the key."""
    with pytest.raises(templates.TemplateError, match=re.escape("MISSING")):
        templates.render(_fixture("missing.tmpl"), {})


def test_render_multiple_missing_placeholders_are_sorted() -> None:
    """The error lists every missing key in sorted order."""
    with pytest.raises(templates.TemplateError, match=re.escape("A, B")):
        templates.render("@@B@@ @@A@@", {})
