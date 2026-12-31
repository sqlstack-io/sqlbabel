"""A whole number's digits in another base, letter by letter."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.text_answers import text_answers
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement, Step
from tests.unit.scripts.form_progress._test_types import (
    AskedRowTestCase,
    DigitsTestCase,
    FloatCheckTestCase,
)

_FILE: str = """
form = "Whole number to binary, hex or another base"

[[requirement]]
warehouse = "clickhouse"
features = ["hex"]
sql = "whole bytes"
operation = "digits of a whole number"
operands = ["a"]
base = 16
below_zero = { bits = 16 }
whole_groups_of = 2
types = [{ a = "int16", result = "text" }]

[[requirement]]
warehouse = "bigquery"
features = ["hex"]
sql = "minus sign"
operation = "digits of a whole number"
operands = ["a"]
base = 16
below_zero = "minus sign"
letters = "small"
types = [{ a = "int64", result = "text" }]

[[requirement]]
warehouse = "duckdb"
features = ["hex"]
sql = "fails below zero"
operation = "digits of a whole number"
operands = ["a"]
base = 36
below_zero = "error"
types = [{ a = "int64", result = "text" }]

[[requirement]]
warehouse = "databricks"
features = ["hex"]
sql = "lowest read as -1"
operation = "digits of a whole number"
operands = [
  { operation = "replace a whole number", operands = ["a"], replaced = "-9223372036854775808", with = "-1" },
]
base = 16
below_zero = { bits = 64 }
types = [{ a = "int64", inner = "int64", result = "text" }]

[[requirement]]
warehouse = "postgres"
features = ["hex"]
sql = "of a sum"
operation = "digits of a whole number"
operands = [{ operation = "add whole numbers", operands = ["a", "a"] }]
base = 16
below_zero = { bits = 32 }
types = [{ a = "int32", inner = "int32", result = "text" }]

[[requirement]]
warehouse = "databricks"
features = ["hex"]
sql = "of a sum in 64"
operation = "digits of a whole number"
operands = [{ operation = "add whole numbers", operands = ["a", "a"] }]
base = 16
below_zero = { bits = 64 }
types = [{ a = "int32", inner = "int32", result = "text" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_BELOW: dict[str, str] = {"error": "number below zero"}
_PAST: dict[str, str] = {"error": "out of range"}
_ONES: str = "F" * 16
_LOWEST: str = "-9223372036854775808"


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("zero fills a byte", "whole bytes", ("0",), "00", True),
        FloatCheckTestCase("zero alone", "whole bytes", ("0",), "0", False),
        FloatCheckTestCase("a third digit adds two", "whole bytes", ("256",), "0100", True),
        FloatCheckTestCase("without the zero", "whole bytes", ("256",), "100", False),
        FloatCheckTestCase("-1 has 16 bits", "whole bytes", ("-1",), "FFFF", True),
        FloatCheckTestCase("-1 in more bits", "whole bytes", ("-1",), _ONES, False),
        FloatCheckTestCase("a minus sign", "minus sign", ("-10",), "-a", True),
        FloatCheckTestCase("capital letters", "minus sign", ("-10",), "-A", False),
        FloatCheckTestCase("the lowest", "minus sign", (_LOWEST,), "-8000000000000000", True),
        FloatCheckTestCase("the last letter", "fails below zero", ("35",), "Z", True),
        FloatCheckTestCase("one more digit", "fails below zero", ("36",), "10", True),
        FloatCheckTestCase("a failure", "fails below zero", ("-1",), _BELOW, True),
        FloatCheckTestCase("another failure", "fails below zero", ("-1",), _PAST, False),
        FloatCheckTestCase("NULL for a failure", "fails below zero", ("-1",), None, False),
        FloatCheckTestCase("a failure above zero", "fails below zero", ("1",), _BELOW, False),
        FloatCheckTestCase("the lowest as -1", "lowest read as -1", (_LOWEST,), _ONES, True),
        FloatCheckTestCase(
            "its own digits", "lowest read as -1", (_LOWEST,), "8000000000000000", False
        ),
        FloatCheckTestCase(
            "the next one is itself",
            "lowest read as -1",
            ("-9223372036854775807",),
            "8000000000000001",
            True,
        ),
        FloatCheckTestCase("NULL stays", "minus sign", (None,), None, True),
        FloatCheckTestCase("NULL is not zero", "minus sign", (None,), "0", False),
        FloatCheckTestCase("a sum too large", "of a sum", ("2147483647",), _PAST, True),
        FloatCheckTestCase("its digits", "of a sum", ("2147483647",), "FFFFFFFE", False),
    ),
    ids=lambda case: case.description,
)
def test_given_digits_when_their_own_warehouse_answers_then_only_the_exact_text_is_right(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true


@pytest.mark.parametrize(
    "test_case",
    (
        DigitsTestCase("a sum that fits", "of a sum", ("1",), ["2"]),
        DigitsTestCase("a sum its bits do not hold", "of a sum", ("2147483647",), [_PAST]),
        DigitsTestCase("one below zero", "of a sum", ("-2147483648",), [_PAST]),
        DigitsTestCase("NULL", "of a sum", (None,), [None]),
        DigitsTestCase("more bits hold it", "of a sum in 64", ("2147483647",), ["FFFFFFFE", _PAST]),
        DigitsTestCase(
            "and one below zero",
            "of a sum in 64",
            ("-2147483648",),
            ["FFFFFFFF00000000", _PAST],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_digits_of_a_sum_when_another_warehouse_answers_then_only_a_large_one_may_differ(
    test_case: DigitsTestCase,
) -> None:
    requirement: Requirement = _REQUIREMENTS[test_case.sql]
    assert isinstance(requirement.asks, Step)
    found: list[str | dict[str, str] | None] = text_answers(
        requirement=requirement, step=requirement.asks, row=test_case.row, is_own=False
    )
    assert found == test_case.expected_answers


@pytest.mark.parametrize(
    "test_case",
    (
        AskedRowTestCase("the lowest", "lowest read as -1", (_LOWEST,)),
        AskedRowTestCase("the next", "lowest read as -1", ("-9223372036854775807",)),
        AskedRowTestCase("what it is read as", "lowest read as -1", ("-1",)),
        AskedRowTestCase("the first with two digits", "fails below zero", ("36",)),
        AskedRowTestCase("the last with one", "fails below zero", ("35",)),
        AskedRowTestCase("a byte more", "whole bytes", ("256",)),
        AskedRowTestCase("NULL", "minus sign", (None,)),
    ),
    ids=lambda case: case.description,
)
def test_given_digits_when_rows_are_asked_then_each_turning_point_is(
    test_case: AskedRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_REQUIREMENTS[test_case.sql])
