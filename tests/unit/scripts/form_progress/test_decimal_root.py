"""What the square root of a decimal gives on BigQuery and PostgreSQL, and what it may differ from."""

from __future__ import annotations

from math import isqrt

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.roots.binary_root import binary_root
from scripts.form_progress.main.roots.judge_decimal_root import judge_decimal_root
from scripts.form_progress.types import Row
from tests.unit.scripts.form_progress._test_types import (
    OwnFloatTestCase,
    RootEndingTestCase,
    RootPairTestCase,
)

_FILE: str = """
form = "Square root"

[[requirement]]
warehouse = "bigquery"
features = ["sqrt"]
sql = "SQRT(a)"
operation = "square root of a decimal"
operands = ["a"]
keeps = "9, in binary"
below_zero = "error"
types = [{ a = [38, 9], result = [38, 9] }]

[[requirement]]
warehouse = "bigquery"
features = ["sqrt"]
sql = "SQRT(a)"
operation = "square root of a decimal"
operands = ["a"]
keeps = "9"
below_zero = "error"
types = [{ a = [10, 2], result = [38, 9] }]

[[requirement]]
warehouse = "postgres"
features = ["sqrt"]
sql = "sqrt(a)"
operation = "square root of a decimal"
operands = ["a"]
keeps = "by value"
below_zero = "error"
types = [{ a = [38, 9], result = "by value" }]
"""
_BIGQUERY, _SHORT, _POSTGRES = parse_requirements(_FILE)
_NAMED: list[str] = ["digits of a decimal's square root"]
# Real BigQuery gives ...625 for the smallest number it rounds wrongly, and ...624 for the one before it.
_LAST_DIGIT_OFF: Row = ("609507855.732797730",)
_ONE_BEFORE: Row = ("609507855.732797729",)
_LONG: str = "24688.212890625"
_EXACT: str = "24688.212890624"
_FLOAT: str = "24688.2128906245"
_ROOT_3: str = "1.732050808"
_FLOAT_3: str = "1.7320508075688772"
_TWO: Row = ("2.000000000",)


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("its own digit", _BIGQUERY, _LAST_DIGIT_OFF, "24688.212890625", True),
        OwnFloatTestCase("the right digit", _BIGQUERY, _LAST_DIGIT_OFF, "24688.212890624", False),
        OwnFloatTestCase("the one before", _BIGQUERY, _ONE_BEFORE, "24688.212890624", True),
        OwnFloatTestCase("5 digits before", _POSTGRES, ("10000.000000000",), "100.0", True),
        OwnFloatTestCase("15 decimals", _POSTGRES, _TWO, "1.414213562373095", True),
        OwnFloatTestCase("16 decimals", _POSTGRES, _TWO, "1.4142135623730950", True),
        OwnFloatTestCase("another last digit", _POSTGRES, _TWO, "1.414213562373096", False),
        OwnFloatTestCase(
            "13 past 9999", _POSTGRES, ("20000.000000000",), "141.4213562373095", True
        ),
        OwnFloatTestCase(
            "15 past 9999", _POSTGRES, ("20000.000000000",), "141.421356237309505", False
        ),
        OwnFloatTestCase("below zero", _POSTGRES, ("-1.000000000",), None, False),
        OwnFloatTestCase("NULL", _POSTGRES, (None,), None, True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_decimal_when_its_root_is_checked_then_the_digits_are_the_warehouses_own(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        RootEndingTestCase("a whole root", 0, 0),
        RootEndingTestCase("ends in 212890624", 212_890_624, 0),
        RootEndingTestCase("ends in 787109375", 787_109_375, 0),
        RootEndingTestCase("one step below a whole root", 999_999_999, 0),
    ),
    ids=lambda case: case.description,
)
def test_given_every_number_nearest_to_a_tie_when_short_then_bigquery_rounds_the_exact_root(
    test_case: RootEndingTestCase,
) -> None:
    """Nothing else with 8 digits before the point can round wrongly, as README.md works out."""
    unit: int = 10**9
    misses: int = 0
    for root in range(test_case.ending, 10**13, unit):
        steps, rest = divmod(root * (root + 1), unit)
        assert rest == 0
        assert isqrt(steps * unit) == root
        misses += binary_root(steps) != root
    assert misses == test_case.expected_misses


@pytest.mark.parametrize(
    "test_case",
    (
        RootPairTestCase("its own", _LONG, _FLOAT, _NAMED, "duckdb", True),
        RootPairTestCase("without the name", _LONG, _FLOAT, [], "duckdb", False),
        RootPairTestCase("the next float", _LONG, "24688.212890624504", _NAMED, "duckdb", False),
        RootPairTestCase("as the source", _LONG, _LONG, _NAMED, "duckdb", False),
        RootPairTestCase("NULL for a number", _LONG, None, _NAMED, "duckdb", False),
        RootPairTestCase("the exact root rounded", _LONG, _EXACT, _NAMED, "postgres", True),
        RootPairTestCase("without the name there", _LONG, _EXACT, [], "postgres", False),
        RootPairTestCase("as the source there", _LONG, _LONG, _NAMED, "postgres", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_long_decimal_when_compared_then_each_side_must_be_exactly_its_own(
    test_case: RootPairTestCase,
) -> None:
    found: bool | None = judge_decimal_root(
        requirement=_BIGQUERY,
        row=_LAST_DIGIT_OFF,
        pair=(test_case.own, test_case.theirs),
        differences=test_case.differences,
        target=test_case.target,
    )
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        RootPairTestCase("the same 9 decimals", _ROOT_3, _ROOT_3, [], "postgres", True),
        RootPairTestCase("one step off", _ROOT_3, "1.732050807", [], "postgres", False),
        RootPairTestCase("a name it does not need", _ROOT_3, _ROOT_3, _NAMED, "postgres", False),
        RootPairTestCase("a float without the name", _ROOT_3, _FLOAT_3, [], "duckdb", False),
        RootPairTestCase("a float", _ROOT_3, _FLOAT_3, _NAMED, "duckdb", True),
    ),
    ids=lambda case: case.description,
)
def test_given_8_digits_before_the_point_when_compared_then_only_postgresql_needs_no_name(
    test_case: RootPairTestCase,
) -> None:
    found: bool | None = judge_decimal_root(
        requirement=_SHORT,
        row=("3.00",),
        pair=(test_case.own, test_case.theirs),
        differences=test_case.differences,
        target=test_case.target,
    )
    assert found is test_case.expected_match
