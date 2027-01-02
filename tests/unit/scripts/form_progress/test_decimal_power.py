"""What PostgreSQL gives for a whole power of a decimal, and what another warehouse may give."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.powers.judge_decimal_power import judge_decimal_power
from tests.unit.scripts.form_progress._test_types import OwnFloatTestCase, RootPairTestCase

_FILE: str = """
form = "Power"

[[requirement]]
warehouse = "postgres"
features = ["power"]
sql = "power(a, 2)"
operation = "whole power of a decimal"
operands = ["a"]
exponent = 2
types = [{ a = [10, 2], result = "by value" }, { a = [5, 2], result = "by value" }]

[[requirement]]
warehouse = "postgres"
features = ["power"]
sql = "power(a, 3)"
operation = "whole power of a decimal"
operands = ["a"]
exponent = 3
types = [{ a = [10, 2], result = "by value" }]
"""
_LONG, _SHORT, _CUBE = parse_requirements(_FILE)
_NAMED: list[str] = ["PostgreSQL drops last digits of a power"]
_LARGEST: str = "99999999.99"
_ROUNDED: str = "9999999998000000.00"
_EXACT: str = "9999999998000000.0001"


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("rounded to 2 decimals", _LONG, (_LARGEST,), _ROUNDED, True),
        OwnFloatTestCase("the exact power", _LONG, (_LARGEST,), _EXACT, False),
        OwnFloatTestCase("one decimal too few", _LONG, (_LARGEST,), "9999999998000000.0", False),
        OwnFloatTestCase("a half goes up", _LONG, ("5000000.05",), "25000000500000.003", True),
        OwnFloatTestCase("not to even", _LONG, ("5000000.05",), "25000000500000.002", False),
        OwnFloatTestCase("just below 1", _LONG, ("0.99",), "0.9801000000000000", True),
        OwnFloatTestCase("just below 0.1", _LONG, ("0.09",), "0.00810000000000000000", False),
        OwnFloatTestCase("2 more below 0.1", _LONG, ("0.09",), "0.008100000000000000", True),
        OwnFloatTestCase("zero", _LONG, ("0.00",), "0.0000000000000000", True),
        OwnFloatTestCase("a cube keeps its sign", _CUBE, ("-2.00",), "-8.0000000000000000", True),
        OwnFloatTestCase("a cube without it", _CUBE, ("-2.00",), "8.0000000000000000", False),
        OwnFloatTestCase("NULL", _LONG, (None,), None, True),
        OwnFloatTestCase("NULL for a number", _LONG, ("2.00",), None, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_decimal_when_its_power_is_checked_then_the_decimals_come_from_its_value(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        RootPairTestCase("the exact power", _ROUNDED, _EXACT, _NAMED, "duckdb", True),
        RootPairTestCase("no name", _ROUNDED, _EXACT, [], "duckdb", False),
        RootPairTestCase("the same lost digits", _ROUNDED, _ROUNDED, _NAMED, "duckdb", False),
        RootPairTestCase("source cut short", "9999999998000000", _EXACT, _NAMED, "duckdb", False),
        RootPairTestCase("NULL elsewhere", _ROUNDED, None, _NAMED, "duckdb", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_long_power_when_judged_then_only_postgresqls_own_loss_is_allowed(
    test_case: RootPairTestCase,
) -> None:
    found: bool | None = judge_decimal_power(
        requirement=_LONG,
        row=(_LARGEST,),
        pair=(test_case.own, test_case.theirs),
        differences=test_case.differences,
        target=test_case.target,
    )
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        RootPairTestCase("no name", "2.2500000000000000", "2.2500", [], "duckdb", True),
        RootPairTestCase("a name", "2.2500000000000000", "2.2500", _NAMED, "duckdb", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_short_power_when_judged_then_no_loss_may_be_named(
    test_case: RootPairTestCase,
) -> None:
    found: bool | None = judge_decimal_power(
        requirement=_SHORT,
        row=("1.50",),
        pair=(test_case.own, test_case.theirs),
        differences=test_case.differences,
        target=test_case.target,
    )
    assert found is test_case.expected_match
