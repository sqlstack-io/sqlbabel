"""A number instead of NaN, or instead of NaN, infinity and NULL."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import FloatCheckTestCase

_FILE: str = """
form = "Replace NaN with a value"

[[requirement]]
warehouse = "databricks"
features = ["nanvl"]
sql = "NaN only"
operation = "replace a floating-point number"
operands = ["a", "b"]
replaces = "NaN"
worked_out = "when needed"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["ifNotFinite"]
sql = "infinity and NULL too"
operation = "replace a floating-point number"
operands = ["a", "b"]
replaces = "NaN, infinity and NULL"
worked_out = "always"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["nanvl"]
sql = "by a divide, when needed"
operation = "replace a floating-point number"
operands = ["a", { operation = "divide floating-point numbers", operands = ["b", "b"], on_zero = "error", past = "infinity or zero" }]
replaces = "NaN"
worked_out = "when needed"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["ifNotFinite"]
sql = "by a divide, always"
operation = "replace a floating-point number"
operands = ["a", { operation = "divide floating-point numbers", operands = ["b", "b"], on_zero = "error", past = "infinity or zero" }]
replaces = "NaN, infinity and NULL"
worked_out = "always"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["ifNotFinite"]
sql = "of a divide"
operation = "replace a floating-point number"
operands = [{ operation = "divide floating-point numbers", operands = ["a", "b"], on_zero = "error", past = "infinity or zero" }, "b"]
replaces = "NaN, infinity and NULL"
worked_out = "always"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_NAN: str = "NaN only"
_ALL: str = "infinity and NULL too"
_NEEDED: str = "by a divide, when needed"
_ALWAYS: str = "by a divide, always"
_FIRST: str = "of a divide"
_BY_ZERO: Answer = {"error": "division by zero"}


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("NaN is replaced", _NAN, ("nan", "2"), "2", True),
        FloatCheckTestCase("a number is not", _NAN, ("7", "2"), "2", False),
        FloatCheckTestCase("infinity stays", _NAN, ("inf", "2"), "inf", True),
        FloatCheckTestCase("NULL stays", _NAN, (None, "2"), None, True),
        FloatCheckTestCase("NULL is not replaced", _NAN, (None, "2"), "2", False),
        FloatCheckTestCase("-0 keeps its sign", _NAN, ("-0.0", "2"), "0", False),
        FloatCheckTestCase("a chosen NULL comes back", _NAN, ("nan", None), None, True),
        FloatCheckTestCase("a chosen NaN comes back", _NAN, ("nan", "nan"), "nan", True),
        FloatCheckTestCase("infinity is replaced", _ALL, ("-inf", "2"), "2", True),
        FloatCheckTestCase("NULL is replaced", _ALL, (None, "2"), "2", True),
        FloatCheckTestCase("NULL does not stay", _ALL, (None, "2"), None, False),
        FloatCheckTestCase("infinity may be chosen", _ALL, ("nan", "inf"), "inf", True),
        FloatCheckTestCase("an unused divide does not fail", _NEEDED, ("7", "0"), "7", True),
        FloatCheckTestCase("an unused divide cannot fail", _NEEDED, ("7", "0"), _BY_ZERO, False),
        FloatCheckTestCase("a needed divide fails", _NEEDED, ("nan", "0"), _BY_ZERO, True),
        FloatCheckTestCase("a divide always done fails", _ALWAYS, ("7", "0"), _BY_ZERO, True),
        FloatCheckTestCase("and gives no answer", _ALWAYS, ("7", "0"), "7", False),
        FloatCheckTestCase("a failed first side is not replaced", _FIRST, ("1", "0"), "0", False),
        FloatCheckTestCase("it fails", _FIRST, ("1", "0"), _BY_ZERO, True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_replacement_when_its_own_warehouse_answers_then_only_what_it_names_is_replaced(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true
