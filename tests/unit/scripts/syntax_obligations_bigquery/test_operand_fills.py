"""Operator operands: every `<x>`, `<y>` and `<z>` of one operator form is filled with one kind of value."""

from __future__ import annotations

import tomllib

from scripts.syntax_obligations_bigquery._helpers.adapt import catalogue_fills, style
from tests.unit.scripts.syntax_obligations_bigquery.helpers import ROOT

OPERANDS: tuple[str, ...] = ("x", "y", "z")
OPERATORS_PREFIX: str = "bq.expressions.operators."


def _kind(fill: str | None) -> str:
    """The kind of literal a fill is: bool, string, number, or the fill itself."""
    if fill is None:
        return "unfilled"
    if fill in ("TRUE", "FALSE"):
        return "bool"
    if fill.startswith("'"):
        return "string"
    if fill.lstrip("-").replace(".", "", 1).isdigit():
        return "number"
    return fill


def test_given_an_operator_form_when_its_operands_are_filled_then_they_share_one_kind() -> None:
    fills: dict[str, str] = catalogue_fills(ROOT)
    forms = tomllib.loads((ROOT / "catalogue" / "expressions.toml").read_text())["form"]
    mixed: dict[str, dict[str, str]] = {}
    for form in forms:
        if not form["id"].startswith(OPERATORS_PREFIX):
            continue
        grammar: str = " ".join(form["grammar"])
        operands: list[str] = [name for name in OPERANDS if f"<{name}>" in grammar]
        if len(operands) < 2:
            continue
        filled: dict[str, str] = style(form=form["id"], family="expressions", fills=fills).fills
        kinds: dict[str, str] = {name: _kind(filled.get(name)) for name in operands}
        if len(set(kinds.values())) != 1 or "unfilled" in kinds.values():
            mixed[form["id"]] = kinds
    assert mixed == {}
