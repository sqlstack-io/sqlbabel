"""A whole number's digits in another base, letter by letter."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.text_answer import text_answer
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement, Step
from tests.unit.scripts.form_progress._test_types import (
    AskedRowTestCase,
    DigitsTestCase,
    FloatCheckTestCase,
    FloatRowTestCase,
)
from tests.unit.scripts.form_progress.helpers import direction_of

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

[[requirement]]
warehouse = "clickhouse"
features = ["hex"]
sql = "of a sum that goes round"
operation = "digits of a whole number"
operands = [{ operation = "add whole numbers", operands = ["a", "1"], past = "wraps" }]
constant_type = "uint64"
base = 16
below_zero = { bits = 64 }
whole_groups_of = 2
types = [{ a = "uint64", inner = "uint64", result = "text" }]

[[requirement]]
warehouse = "duckdb"
features = ["hex"]
sql = "NULL below zero"
operation = "digits of a whole number"
operands = [{ operation = "add whole numbers", operands = ["a", "a"], past = "NULL" }]
base = 2
below_zero = "NULL"
types = [{ a = "int8", inner = "int8", result = "text" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_BELOW: dict[str, str] = {"error": "number below zero"}
_WRAPPED: str = "ClickHouse answer that wrapped round"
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
        DigitsTestCase("a sum that fits", "of a sum", ("1",), "2"),
        DigitsTestCase("the largest", "of a sum", ("1073741823",), "7FFFFFFE"),
        DigitsTestCase("one too large", "of a sum", ("1073741824",), _PAST),
        DigitsTestCase("the lowest", "of a sum", ("-1073741824",), "80000000"),
        DigitsTestCase("one below it", "of a sum", ("-1073741825",), _PAST),
        DigitsTestCase("more bits would hold it", "of a sum in 64", ("1073741824",), _PAST),
        DigitsTestCase("NULL", "of a sum", (None,), None),
        DigitsTestCase("zero has a digit", "NULL below zero", ("0",), "0"),
        DigitsTestCase("the last that fits", "NULL below zero", ("63",), "1111110"),
        DigitsTestCase("NULL for one too large", "NULL below zero", ("64",), None),
        DigitsTestCase("NULL for one below zero", "NULL below zero", ("-1",), None),
        DigitsTestCase("NULL for one too low", "NULL below zero", ("-65",), None),
    ),
    ids=lambda case: case.description,
)
def test_given_digits_of_a_sum_when_it_is_too_large_then_only_the_failure_is_right(
    test_case: DigitsTestCase,
) -> None:
    requirement: Requirement = _REQUIREMENTS[test_case.sql]
    assert isinstance(requirement.asks, Step)
    found: str | dict[str, str] | None = text_answer(
        requirement=requirement, step=requirement.asks, row=test_case.row
    )
    assert found == test_case.expected_answer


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
        AskedRowTestCase("the first sum too large", "NULL below zero", ("64",)),
        AskedRowTestCase("the last that fits", "NULL below zero", ("63",)),
    ),
    ids=lambda case: case.description,
)
def test_given_digits_when_rows_are_asked_then_each_turning_point_is(
    test_case: AskedRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_REQUIREMENTS[test_case.sql])


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            description="a failure for 00",
            requirement=_REQUIREMENTS["of a sum that goes round"],
            row=("18446744073709551615",),
            own="00",
            theirs=_PAST,
            differences=[_WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="unnamed",
            requirement=_REQUIREMENTS["of a sum that goes round"],
            row=("18446744073709551615",),
            own="00",
            theirs=_PAST,
            differences=[],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="00 for 00",
            requirement=_REQUIREMENTS["of a sum that goes round"],
            row=("18446744073709551615",),
            own="00",
            theirs="00",
            differences=[_WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="a digit more",
            requirement=_REQUIREMENTS["of a sum that goes round"],
            row=("18446744073709551615",),
            own="00",
            theirs="010000000000000000",
            differences=[_WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="not what the source gives",
            requirement=_REQUIREMENTS["of a sum that goes round"],
            row=("18446744073709551615",),
            own="01",
            theirs=_PAST,
            differences=[_WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="a failure of one that fits",
            requirement=_REQUIREMENTS["of a sum that goes round"],
            row=("18446744073709551614",),
            own="FFFFFFFFFFFFFFFF",
            theirs=_PAST,
            differences=[_WRAPPED],
            expected_outcome="wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_digits_of_a_sum_when_it_went_round_then_another_warehouse_must_fail(
    test_case: FloatRowTestCase,
) -> None:
    column: dict[str, list[int]] = {"decimal": [20, 0]}
    assert direction_of(test_case=test_case, column=column) == test_case.expected_outcome
