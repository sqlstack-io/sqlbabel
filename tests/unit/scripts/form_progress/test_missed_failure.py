"""When an answer may stand beside another warehouse's failure."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.missed_failure import missed_failure
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import MissedFailureTestCase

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
_ROOT_ENTRY: str = """
[[requirement]]
warehouse = "bigquery"
features = ["sqrt"]
sql = "a / SQRT(b)"
operation = "divide floating-point numbers"
operands = ["a", { operation = "square root", operands = ["b"], below_zero = "error" }]
on_zero = "error"
past = "error or zero"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]
"""
_WHOLE_ENTRY: str = """
[[requirement]]
warehouse = "bigquery"
features = ["divide"]
sql = "SAFE.DIV({name}(a, -1), b)"
operation = "whole-number divide"
operands = [{{ operation = "{operation}", operands = ["a", "-1"], on_zero = "error"{sign} }}, "b"]
on_zero = "NULL, also when too large"
constant_type = "int64"
hides = "beside NULL, not beside zero"
types = [{{ a = "int64", b = "int64", inner = "int64", result = "int64" }}]
"""
_OF_DIV, _OF_MOD = parse_requirements(
    'form = "Divide"\n'
    + _WHOLE_ENTRY.format(name="DIV", operation="whole-number divide", sign="")
    + _WHOLE_ENTRY.format(name="MOD", operation="remainder", sign=", sign = \"the dividend's\"")
)
_MARKED, _PLAIN, _BESIDE_NULL, _FLOAT, _SAFE, _OF_ROOT, _OF_PLAIN_ROOT = parse_requirements(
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
    + _ROOT_ENTRY.replace("on_zero", 'hides = "beside NULL"\non_zero')
    + _ROOT_ENTRY
)
_BY_ZERO: Answer = {"error": "division by zero"}
_NEGATIVE: Answer = {"error": "square root of a negative number"}
_TOO_LARGE: Answer = {"error": "out of range"}
_SMALLEST: str = "-9223372036854775808"
_LARGE: str = "number too large that went unnoticed"
_ZERO: str = "divide by zero that went unnoticed"
_ROOT: str = "square root of a negative number that went unnoticed"


@pytest.mark.parametrize(
    "test_case",
    (
        MissedFailureTestCase("answers 0", _MARKED, ("1", "0"), "0", _BY_ZERO, _ZERO),
        MissedFailureTestCase("answers NULL", _MARKED, ("1", "0"), None, _BY_ZERO, _ZERO),
        MissedFailureTestCase("answers a number", _MARKED, ("1", "0"), "7", _BY_ZERO, None),
        MissedFailureTestCase("the divisor is not 0", _MARKED, ("0", "1"), "0", _BY_ZERO, None),
        MissedFailureTestCase("NULL over 0 is NULL", _MARKED, (None, "0"), None, _BY_ZERO, None),
        MissedFailureTestCase("the tree marks nothing", _PLAIN, ("1", "0"), "0", _BY_ZERO, None),
        MissedFailureTestCase("the other one answers", _MARKED, ("1", "0"), "0", "7", None),
        MissedFailureTestCase("beside NULL, NULL", _BESIDE_NULL, ("1", "0"), None, _BY_ZERO, _ZERO),
        MissedFailureTestCase("beside NULL, 0", _BESIDE_NULL, ("1", "0"), "0", _BY_ZERO, None),
        MissedFailureTestCase("a safe divide", _SAFE, ("1", "0"), None, _BY_ZERO, None),
        MissedFailureTestCase("floats, NULL", _FLOAT, ("1", "0"), None, _BY_ZERO, _ZERO),
        MissedFailureTestCase("floats, NaN", _FLOAT, ("1", "0"), "NaN", _BY_ZERO, None),
        MissedFailureTestCase("floats, NULL over 0", _FLOAT, (None, "0"), None, _BY_ZERO, None),
        MissedFailureTestCase("a root", _OF_ROOT, (None, "-1"), None, _NEGATIVE, _ROOT),
        MissedFailureTestCase("a root beside 0", _OF_ROOT, ("0", "-1"), None, _NEGATIVE, None),
        MissedFailureTestCase("a root given as 0", _OF_ROOT, (None, "-1"), "0", _NEGATIVE, None),
        MissedFailureTestCase("a root of -0", _OF_ROOT, (None, "-0.0"), None, _NEGATIVE, None),
        MissedFailureTestCase("another failure", _OF_ROOT, (None, "-1"), None, _BY_ZERO, None),
        MissedFailureTestCase("no mark", _OF_PLAIN_ROOT, (None, "-1"), None, _NEGATIVE, None),
        MissedFailureTestCase("the root of NULL", _OF_ROOT, ("1", None), None, _NEGATIVE, None),
        MissedFailureTestCase("DIV", _OF_DIV, (_SMALLEST, None), None, _TOO_LARGE, _LARGE),
        MissedFailureTestCase("DIV over 0", _OF_DIV, (_SMALLEST, "0"), None, _TOO_LARGE, None),
        MissedFailureTestCase("DIV that fits", _OF_DIV, ("7", None), None, _TOO_LARGE, None),
        MissedFailureTestCase("DIV by -1", _OF_DIV, (_SMALLEST, None), None, _BY_ZERO, None),
        MissedFailureTestCase("MOD", _OF_MOD, (_SMALLEST, None), None, _TOO_LARGE, None),
        MissedFailureTestCase("it fails too", _OF_ROOT, (None, "-1"), _NEGATIVE, None, None),
    ),
    ids=lambda case: case.description,
)
def test_given_two_answers_when_one_fails_then_only_a_failure_that_was_missed_has_a_name(
    test_case: MissedFailureTestCase,
) -> None:
    found: str | None = missed_failure(
        requirement=test_case.requirement,
        row=test_case.row,
        pair=(test_case.own, test_case.theirs),
    )
    assert found == test_case.expected_difference
