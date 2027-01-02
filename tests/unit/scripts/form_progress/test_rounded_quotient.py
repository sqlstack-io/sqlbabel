"""What a rounded PostgreSQL divide gives there, and what it may differ from."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Progress
from scripts.form_progress.types import Answer, Row
from tests.unit.scripts.form_progress._test_types import AnswersTestCase, OwnFloatTestCase
from tests.unit.scripts.form_progress.helpers import TREE, progress

_FILE: str = """
form = "Round"

[[requirement]]
warehouse = "postgres"
features = ["round"]
sql = "round(a / b, 2)"
operation = "round a PostgreSQL divide"
operands = [{ operation = "exact divide", operands = ["a", "b"], on_zero = "error", rounding = "half away from zero" }]
digits = 2
rounding = "half away from zero"
types = [{ a = [19, 0], b = [19, 0], inner = "by value", result = [22, 2] }]

[[requirement]]
warehouse = "postgres"
features = ["floor"]
sql = "floor(a / b)"
operation = "round a PostgreSQL divide"
operands = [{ operation = "exact divide", operands = ["a", "b"], on_zero = "error", rounding = "half away from zero" }]
digits = 0
rounding = "down"
types = [{ a = [19, 0], b = [19, 0], inner = "by value", result = [20, 0] }]

[[requirement]]
warehouse = "postgres"
features = ["round"]
sql = "round(a / b, -5)"
operation = "round a PostgreSQL divide"
operands = [{ operation = "exact divide", operands = ["a", "b"], on_zero = "error", rounding = "half away from zero" }]
digits = -5
rounding = "half away from zero"
types = [{ a = [19, 0], b = [19, 0], inner = "by value", result = [20, 0] }]

[[requirement]]
warehouse = "postgres"
features = ["trunc"]
sql = "trunc(a / b, -5)"
operation = "round a PostgreSQL divide"
operands = [{ operation = "exact divide", operands = ["a", "b"], on_zero = "error", rounding = "half away from zero" }]
digits = -5
rounding = "toward zero"
types = [{ a = [19, 0], b = [19, 0], inner = "by value", result = [20, 0] }]
"""
_ROUND, _FLOOR, _ROUND_TENS, _TRUNC_TENS = parse_requirements(_FILE)
_NAMED: list[str] = ["PostgreSQL divide rounded twice"]
# PostgreSQL first rounds it to 2.0050000000000000, which is a half.
_BELOW_HALF: Row = ("2004999999999999999", "1000000000000000000")
_BELOW_TWO: Row = ("1999999999999999999", "1000000000000000000")
# The quotient is 3333333333333333332.666..., and PostgreSQL keeps none of its decimals.
_NO_DECIMALS: Row = ("9999999999999999998", "3")
# The quotients are just below 50000 and 100000, which PostgreSQL first rounds them to.
_BELOW_HALF_STEP: Row = ("4999999999999999999", "100000000000000")
_ABOVE_HALF_STEP_DOWN: Row = ("-4999999999999999999", "100000000000000")
_BELOW_STEP: Row = ("999999999999999998", "10000000000000")
_ABOVE_STEP_DOWN: Row = ("-999999999999999998", "10000000000000")


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("rounded twice", _ROUND, _BELOW_HALF, "2.01", True),
        OwnFloatTestCase("rounded once", _ROUND, _BELOW_HALF, "2.00", False),
        OwnFloatTestCase("a floor of a rounded number", _FLOOR, _BELOW_TWO, "2", True),
        OwnFloatTestCase("a floor of the exact one", _FLOOR, _BELOW_TWO, "1", False),
        OwnFloatTestCase("no decimals", _ROUND, _NO_DECIMALS, "3333333333333333333.00", True),
        OwnFloatTestCase("decimals it lost", _ROUND, _NO_DECIMALS, "3333333333333333332.67", False),
        OwnFloatTestCase("tens, twice", _ROUND_TENS, _BELOW_HALF_STEP, "100000", True),
        OwnFloatTestCase("tens, once", _ROUND_TENS, _BELOW_HALF_STEP, "0", False),
        OwnFloatTestCase("tens below 0", _ROUND_TENS, _ABOVE_HALF_STEP_DOWN, "-100000", True),
        OwnFloatTestCase("tens below 0, once", _ROUND_TENS, _ABOVE_HALF_STEP_DOWN, "0", False),
        OwnFloatTestCase("tens cut, twice", _TRUNC_TENS, _BELOW_STEP, "100000", True),
        OwnFloatTestCase("tens cut, once", _TRUNC_TENS, _BELOW_STEP, "0", False),
        OwnFloatTestCase("tens cut below 0", _TRUNC_TENS, _ABOVE_STEP_DOWN, "-100000", True),
        OwnFloatTestCase("tens cut below 0, once", _TRUNC_TENS, _ABOVE_STEP_DOWN, "0", False),
        OwnFloatTestCase("a number beside NULL", _ROUND, (None, "3"), "1.00", False),
        OwnFloatTestCase("NULL beside NULL", _ROUND, (None, "3"), None, True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_rounded_divide_when_checked_then_postgresql_rounds_it_twice(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found == test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        AnswersTestCase("each its own", "2.01", "2.00", _NAMED, "known_difference"),
        AnswersTestCase("not named", "2.01", "2.00", [], "wrong"),
        AnswersTestCase("both rounded twice", "2.01", "2.01", _NAMED, "wrong"),
        AnswersTestCase("both rounded once", "2.00", "2.00", _NAMED, "wrong"),
        AnswersTestCase("the wrong way round", "2.00", "2.01", _NAMED, "wrong"),
        AnswersTestCase("another number", "2.01", "1.99", _NAMED, "wrong"),
        AnswersTestCase("NULL for a number", "2.01", None, _NAMED, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_rounded_divide_when_compared_then_each_side_must_be_exactly_its_own(
    test_case: AnswersTestCase,
) -> None:
    same: dict[Row, Answer] = dict.fromkeys(required_rows(_ROUND), None)
    assert _BELOW_HALF in same
    found: Progress = progress(
        tree=TREE,
        own=same | {_BELOW_HALF: test_case.own},
        theirs=same | {_BELOW_HALF: test_case.theirs},
        differences=test_case.differences,
        requirement=_ROUND,
    )
    assert found.directions["postgres to duckdb"] == {test_case.expected_outcome: 1}
