"""The square root of a floating-point number."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.floats import float_answer
from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.float_row import float_row
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement, WorkedFloat
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import (
    ExtremeRowTestCase,
    NegativeRootTestCase,
    SquareRootTestCase,
)

_FILE: str = """
form = "Square root"

[[requirement]]
warehouse = "snowflake"
features = ["sqrt"]
sql = "fails"
operation = "square root"
operands = ["a"]
below_zero = "error"
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "duckdb"
features = ["sqrt"]
sql = "gives NaN"
operation = "square root"
operands = ["a"]
below_zero = "NaN"
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "duckdb"
features = ["sqrt"]
sql = "of a sum"
operation = "square root"
operands = [{ operation = "add floating-point numbers", operands = ["a", "b"], past = "infinity or zero" }]
below_zero = "NaN"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_FAILS: str = "fails"
_NAN: str = "gives NaN"
_NEGATIVE: str = "square root of a negative number"
_LEAST: str = "-5e-324"
# The next number after 2 to the power 52. Its root is just below the middle of 67108864 and the next one.
_NEAR_HALF: str = "4503599627370497.0"


@pytest.mark.parametrize(
    "test_case",
    (
        SquareRootTestCase("a whole root", _FAILS, "4", "2.0", frozenset()),
        SquareRootTestCase("-0 keeps its sign", _FAILS, "-0.0", "-0.0", frozenset()),
        SquareRootTestCase("NaN is not below zero", _FAILS, "nan", "nan", frozenset()),
        SquareRootTestCase("infinity", _NAN, "inf", "inf", frozenset()),
        SquareRootTestCase("just below zero fails", _FAILS, _LEAST, "None", frozenset({_NEGATIVE})),
        SquareRootTestCase("just below zero is NaN", _NAN, _LEAST, "nan", frozenset()),
        SquareRootTestCase("just below the middle", _NAN, _NEAR_HALF, "67108864.0", frozenset()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_number_when_its_root_is_worked_out_then_it_is_rounded_once_and_fails_below_zero(
    test_case: SquareRootTestCase,
) -> None:
    found: WorkedFloat = float_answer(
        requirement=_REQUIREMENTS[test_case.sql], row=(test_case.number,)
    )
    assert (repr(found.number), found.errors) == (
        test_case.expected_answer,
        test_case.expected_errors,
    )


@pytest.mark.parametrize(
    "test_case",
    (
        NegativeRootTestCase("the same failure", "-1", {"error": _NEGATIVE}, "exact"),
        NegativeRootTestCase("another failure", "-1", {"error": "out of range"}, "wrong"),
        NegativeRootTestCase("NaN instead", "-1", "NaN", "wrong"),
        NegativeRootTestCase("NULL instead", "-1", None, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_root_that_fails_when_another_warehouse_answers_then_only_that_failure_is_right(
    test_case: NegativeRootTestCase,
) -> None:
    own: Answer = {"error": _NEGATIVE}
    outcome: str = float_row(
        requirement=_REQUIREMENTS[_FAILS],
        row=(test_case.number,),
        pair=(own, test_case.theirs),
        differences=["outside what floating point holds"],
    )
    assert outcome == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        ExtremeRowTestCase("just below zero", _FAILS, (_LEAST,)),
        ExtremeRowTestCase("just below a middle", _FAILS, (_NEAR_HALF,)),
        ExtremeRowTestCase("-0", _FAILS, ("-0.0",)),
        ExtremeRowTestCase("a sum just below zero", "of a sum", (_LEAST, "0")),
        ExtremeRowTestCase("a sum just below a middle", "of a sum", (_NEAR_HALF, "0")),
    ),
    ids=lambda case: case.description,
)
def test_given_a_root_when_rows_are_asked_for_then_those_near_zero_and_near_a_middle_are(
    test_case: ExtremeRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_REQUIREMENTS[test_case.sql])
