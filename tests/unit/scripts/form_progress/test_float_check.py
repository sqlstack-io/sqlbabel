"""Whether a floating-point number is NaN, infinite or finite."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.float_row import float_row
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import (
    CheckedElsewhereTestCase,
    FloatCheckTestCase,
)

_FILE: str = """
form = "Is it infinite"

[[requirement]]
warehouse = "duckdb"
features = ["isfinite"]
sql = "finite"
operation = "is finite"
operands = ["a"]
null = "NULL"
types = [{ a = "float64", result = "true or false" }]

[[requirement]]
warehouse = "databricks"
features = ["isnan"]
sql = "NaN, false for NULL"
operation = "is not a number"
operands = ["a"]
null = "false"
types = [{ a = "float64", result = "true or false" }]

[[requirement]]
warehouse = "clickhouse"
features = ["isInfinite"]
sql = "infinite as a number"
operation = "is infinite"
operands = ["a"]
null = "NULL"
types = [{ a = "float64", result = "uint8" }]

[[requirement]]
warehouse = "clickhouse"
features = ["isNaN"]
sql = "NaN plus 1"
operation = "add whole numbers"
operands = [{ operation = "is not a number", operands = ["a"], null = "NULL" }, "1"]
constant_type = "uint8"
types = [{ a = "float64", inner = "uint8", result = "uint16" }]

[[requirement]]
warehouse = "bigquery"
features = ["is-nan"]
sql = "NaN of a divide that fails"
operation = "is not a number"
operands = [{ operation = "divide floating-point numbers", operands = ["a", "b"], on_zero = "error", past = "error or zero" }]
null = "NULL"
types = [{ a = "float64", b = "float64", inner = "float64", result = "true or false" }]

[[requirement]]
warehouse = "bigquery"
features = ["is-inf"]
sql = "infinite product that fails"
operation = "is infinite"
operands = [{ operation = "multiply floating-point numbers", operands = ["a", "a"], past = "error or zero" }]
null = "NULL"
types = [{ a = "float64", inner = "float64", result = "true or false" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_FINITE: str = "finite"
_NAN: str = "NaN, false for NULL"
_DIGIT: str = "infinite as a number"
_PLUS: str = "NaN plus 1"
_FAILS: str = "NaN of a divide that fails"
_PRODUCT: str = "infinite product that fails"
_TOO_LARGE: Answer = {"error": "out of range"}


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("NaN is not finite", _FINITE, ("nan",), "false", True),
        FloatCheckTestCase("infinity is not finite", _FINITE, ("-inf",), "false", True),
        FloatCheckTestCase("the largest is finite", _FINITE, ("1.79e308",), "true", True),
        FloatCheckTestCase("NULL stays NULL", _FINITE, (None,), None, True),
        FloatCheckTestCase("NULL is not false", _FINITE, (None,), "false", False),
        FloatCheckTestCase("true is not 1", _FINITE, ("1",), "1", False),
        FloatCheckTestCase("NULL is false", _NAN, (None,), "false", True),
        FloatCheckTestCase("false is not NULL", _NAN, (None,), None, False),
        FloatCheckTestCase("infinity is a number", _NAN, ("inf",), "true", False),
        FloatCheckTestCase("1 for infinity", _DIGIT, ("inf",), "1", True),
        FloatCheckTestCase("1 is not true", _DIGIT, ("inf",), "true", False),
        FloatCheckTestCase("0 for NaN", _DIGIT, ("nan",), "0", True),
        FloatCheckTestCase("NaN and 1 make 2", _PLUS, ("nan",), "2", True),
        FloatCheckTestCase("a number and 1 make 1", _PLUS, ("0",), "1", True),
        FloatCheckTestCase("NULL and 1 make NULL", _PLUS, (None,), None, True),
        FloatCheckTestCase(
            "a failure inside it fails", _FAILS, ("0", "0"), {"error": "division by zero"}, True
        ),
        FloatCheckTestCase("a failure is not true", _FAILS, ("0", "0"), "true", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_check_when_its_own_warehouse_answers_then_only_the_right_kind_of_answer_is_true(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true


@pytest.mark.parametrize(
    "test_case",
    (
        CheckedElsewhereTestCase("both true", _FINITE, "true", "true", "exact"),
        CheckedElsewhereTestCase("1 for true", _FINITE, "true", "1", "wrong"),
        CheckedElsewhereTestCase("false for NULL", _FINITE, None, "false", "wrong"),
        CheckedElsewhereTestCase("NULL for false", _FINITE, "false", None, "wrong"),
        CheckedElsewhereTestCase("true for 1", _DIGIT, "1", "true", "wrong"),
        CheckedElsewhereTestCase("both 0", _DIGIT, "0", "0", "exact"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_check_when_another_warehouse_answers_then_true_is_not_1_and_false_is_not_null(
    test_case: CheckedElsewhereTestCase,
) -> None:
    outcome: str = float_row(
        requirement=_REQUIREMENTS[test_case.sql],
        row=("1",),
        pair=(test_case.own, test_case.theirs),
        differences=["outside what floating point holds"],
    )
    assert outcome == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        CheckedElsewhereTestCase(
            "infinite there", _PRODUCT, _TOO_LARGE, "true", "known_difference"
        ),
        CheckedElsewhereTestCase("not infinite there", _PRODUCT, _TOO_LARGE, "false", "wrong"),
        CheckedElsewhereTestCase("1 there", _PRODUCT, _TOO_LARGE, "1", "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_product_too_large_when_only_one_warehouse_fails_then_the_other_must_call_it_infinite(
    test_case: CheckedElsewhereTestCase,
) -> None:
    outcome: str = float_row(
        requirement=_REQUIREMENTS[test_case.sql],
        row=("1e300",),
        pair=(test_case.own, test_case.theirs),
        differences=["outside what floating point holds"],
        target_warehouse="duckdb",
    )
    assert outcome == test_case.expected_outcome
