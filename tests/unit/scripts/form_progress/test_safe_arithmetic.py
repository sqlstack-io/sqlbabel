"""Adds, subtracts and multiplies that are NULL past their type."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from tests.unit.scripts.form_progress._test_types import FloatCheckTestCase

_FILE: str = """
form = "Add, subtract and multiply, NULL on overflow"

[[requirement]]
warehouse = "databricks"
features = ["try_multiply"]
sql = "safe"
operation = "multiply whole numbers"
operands = ["a", "b"]
types = [{ a = "int8", b = "int8", past = "NULL", result = "int8" }]

[[requirement]]
warehouse = "databricks"
features = ["try_multiply"]
sql = "plain around safe"
operation = "add whole numbers"
operands = [{ operation = "multiply whole numbers", operands = ["a", "b"], past = "NULL" }, "a"]
types = [{ a = "int8", b = "int8", inner = "int8", result = "int8" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_RANGE: dict[str, str] = {"error": "out of range"}


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("the smallest fits", "safe", ("-64", "2"), "-128", True),
        FloatCheckTestCase("and is not NULL", "safe", ("-64", "2"), None, False),
        FloatCheckTestCase("one past the largest", "safe", ("-128", "-1"), None, True),
        FloatCheckTestCase("which does not fail", "safe", ("-128", "-1"), _RANGE, False),
        FloatCheckTestCase("nor wrap", "safe", ("-128", "-1"), "-128", False),
        FloatCheckTestCase("the NULL carries on", "plain around safe", ("64", "2"), None, True),
        FloatCheckTestCase(
            "a plain step past its type still fails",
            "plain around safe",
            ("127", "1"),
            _RANGE,
            True,
        ),
        FloatCheckTestCase(
            "and is not NULL itself", "plain around safe", ("127", "1"), None, False
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_safe_calculation_when_its_own_warehouse_answers_then_only_its_own_overflow_is_null(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true
