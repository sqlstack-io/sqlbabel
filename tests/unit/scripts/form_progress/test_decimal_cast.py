"""A cast to a decimal with more than 38 digits: every digit kept, rounded only before it, and of NULL."""

from __future__ import annotations

from typing import Any

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from tests.unit.scripts.form_progress._test_types import FloatCheckTestCase, FloatRowTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_FILE: str = """
form = "Decimals with more than 38 digits"

[[requirement]]
warehouse = "bigquery"
features = ["cast"]
sql = "kept"
operation = "cast to a decimal"
operands = ["a"]
null = "NULL"
types = [{ a = [76, 38], result = [76, 38] }]

[[requirement]]
warehouse = "postgres"
features = ["cast"]
sql = "rounded"
operation = "cast to a decimal"
operands = [
  { operation = "round", operands = ["a"], digits = 1, rounding = "half away from zero", past = "error" },
]
null = "NULL"
types = [{ a = [38, 2], inner = [38, 1], result = [60, 1] }]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "no NULL"
operation = "cast to a decimal"
operands = ["a"]
null = "error"
types = [{ a = "int64", result = [60, 2] }]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "long"
operation = "cast to a decimal"
operands = ["a"]
null = "NULL"
types = [{ a = [60, 10], result = [76, 10] }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_PAST: dict[str, str] = {"error": "out of range"}
_OF_NULL: dict[str, str] = {"error": "cast of NULL"}
_NO_NULL: str = "ClickHouse cast that fails on NULL"
_LAST: str = "99999999999999999999999999999999999999.99999999999999999999999999999999999999"
_LARGEST: str = "578960446186580977117854925043439539266.34992332820282019728792003956564819967"
_FIFTY: str = f"{'9' * 50}.{'9' * 10}"
_COLUMN: dict[str, Any] = {"whole": [64, True]}


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("all 76 digits", "kept", (_LAST,), _LAST, True),
        FloatCheckTestCase("one digit short", "kept", (_LAST,), _LAST[:-1] + "8", False),
        FloatCheckTestCase("the 77th digit", "kept", (_LARGEST,), _LARGEST, True),
        FloatCheckTestCase("no failure at the 77th", "kept", (_LARGEST,), _PAST, False),
        FloatCheckTestCase("nor another number there", "kept", (_LARGEST,), _LAST, False),
        FloatCheckTestCase("50 digits", "long", (_FIFTY,), _FIFTY, True),
        FloatCheckTestCase("no failure at 50", "long", (_FIFTY,), _PAST, False),
        FloatCheckTestCase("NULL stays", "kept", (None,), None, True),
        FloatCheckTestCase("a carry above", "rounded", ("999.95",), "1000.0", True),
        FloatCheckTestCase("a carry below", "rounded", ("-999.95",), "-1000.0", True),
        FloatCheckTestCase("not cut", "rounded", ("-999.95",), "-999.9", False),
        FloatCheckTestCase("nor kept", "rounded", ("999.95",), "999.95", False),
        FloatCheckTestCase("NULL fails", "no NULL", (None,), _OF_NULL, True),
        FloatCheckTestCase("and is not NULL", "no NULL", (None,), None, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_wide_cast_when_its_own_warehouse_answers_then_only_every_digit_is_right(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            description="fewer zeros",
            requirement=_REQUIREMENTS["no NULL"],
            row=("7",),
            own="7.00",
            theirs="7",
            differences=[],
            expected_outcome="exact",
        ),
        FloatRowTestCase(
            description="through floating point",
            requirement=_REQUIREMENTS["no NULL"],
            row=("9223372036854775807",),
            own="9223372036854775807.00",
            theirs="9223372036854775808",
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="NULL",
            requirement=_REQUIREMENTS["no NULL"],
            row=(None,),
            own=_OF_NULL,
            theirs=None,
            differences=[_NO_NULL],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="NULL, unnamed",
            requirement=_REQUIREMENTS["no NULL"],
            row=(None,),
            own=_OF_NULL,
            theirs=None,
            differences=[],
            expected_outcome="wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_wide_cast_when_another_warehouse_answers_then_it_is_the_same_number(
    test_case: FloatRowTestCase,
) -> None:
    assert direction_of(test_case=test_case, column=_COLUMN) == test_case.expected_outcome
