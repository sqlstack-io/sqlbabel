"""When an answer may stand beside another warehouse's divide by zero."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.misses_zero import misses_zero
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import MissedZeroTestCase

_TYPES: str = "[{ a = [10, 2], b = [5, 2], inner = [18, 8], result = [28, 10] }]"
_ENTRY: str = """
[[requirement]]
warehouse = "snowflake"
features = ["multiply"]
sql = "(a / b) * a"
operation = "multiply"
operands = [{ operation = "exact divide", operands = ["a", "b"], rounding = "half away from zero", on_zero = "error" }, "a"]
"""
_FLOAT_ENTRY: str = """
[[requirement]]
warehouse = "bigquery"
features = ["multiply"]
sql = "(a / b) * a"
operation = "multiply floating-point numbers"
operands = [{ operation = "divide floating-point numbers", operands = ["a", "b"], on_zero = "error" }, "a"]
hides = "beside NULL"
past = "error or zero"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]
"""
_MARKED, _PLAIN, _BESIDE_NULL, _FLOAT, _SAFE = parse_requirements(
    'form = "Multiply"\n'
    + _ENTRY
    + f'hides = "beside zero or NULL"\ntypes = {_TYPES}\n'
    + _ENTRY
    + f"types = {_TYPES}\n"
    + _ENTRY
    + f'hides = "beside NULL"\ntypes = {_TYPES}\n'
    + _FLOAT_ENTRY
    + _ENTRY.replace('on_zero = "error"', 'on_zero = "NULL"')
    + f'hides = "beside zero or NULL"\ntypes = {_TYPES}\n'
)
_BY_ZERO: Answer = {"error": "division by zero"}


@pytest.mark.parametrize(
    "test_case",
    (
        MissedZeroTestCase("answers 0", _MARKED, ("1", "0"), "0", _BY_ZERO, True),
        MissedZeroTestCase("answers NULL", _MARKED, ("1", "0"), None, _BY_ZERO, True),
        MissedZeroTestCase("answers a number", _MARKED, ("1", "0"), "7", _BY_ZERO, False),
        MissedZeroTestCase("the divisor is not 0", _MARKED, ("0", "1"), "0", _BY_ZERO, False),
        MissedZeroTestCase("NULL over 0 is NULL", _MARKED, (None, "0"), None, _BY_ZERO, False),
        MissedZeroTestCase("the tree marks nothing", _PLAIN, ("1", "0"), "0", _BY_ZERO, False),
        MissedZeroTestCase("the other one answers", _MARKED, ("1", "0"), "0", "7", False),
        MissedZeroTestCase("beside NULL, NULL", _BESIDE_NULL, ("1", "0"), None, _BY_ZERO, True),
        MissedZeroTestCase("beside NULL, 0", _BESIDE_NULL, ("1", "0"), "0", _BY_ZERO, False),
        MissedZeroTestCase("a safe divide", _SAFE, ("1", "0"), None, _BY_ZERO, False),
        MissedZeroTestCase("floats, NULL", _FLOAT, ("1", "0"), None, _BY_ZERO, True),
        MissedZeroTestCase("floats, NaN", _FLOAT, ("1", "0"), "NaN", _BY_ZERO, False),
        MissedZeroTestCase("floats, NULL over 0", _FLOAT, (None, "0"), None, _BY_ZERO, False),
    ),
    ids=lambda case: case.description,
)
def test_given_two_answers_when_one_divides_by_zero_then_only_a_missed_one_is_allowed(
    test_case: MissedZeroTestCase,
) -> None:
    requirement: Requirement = test_case.requirement
    found: bool = misses_zero(
        requirement=requirement, row=test_case.row, pair=(test_case.own, test_case.theirs)
    )
    assert found is test_case.expected_missed
