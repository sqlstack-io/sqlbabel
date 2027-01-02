"""What a floating-point number rounded into a BIGINT gives on Databricks."""

from __future__ import annotations

from typing import Any

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress._helpers.trees import is_expected
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.roundings.bigint_ends import bigint_ends
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from tests.unit.scripts.form_progress._test_types import (
    BigintEndsTestCase,
    FloatRowTestCase,
    OwnFloatTestCase,
    WrittenDivisorTestCase,
)
from tests.unit.scripts.form_progress.helpers import bigint_tree, direction_of

_FILE: str = """
form = "Floor"

[[requirement]]
warehouse = "databricks"
features = ["floor"]
sql = "floor(a)"
operation = "round a floating-point number into a BIGINT"
operands = ["a"]
rounding = "down"
types = [{ a = "float64", result = "int64" }]

[[requirement]]
warehouse = "databricks"
features = ["floor"]
sql = "floor(a / b)"
operation = "round a floating-point number into a BIGINT"
operands = [{ operation = "divide floating-point numbers", operands = ["a", "b"], on_zero = "error", past = "infinity or zero" }]
rounding = "down"
types = [
  { a = "int64", b = "int64", inner = "float64", inner_as_float = { a = "nearest", b = "nearest" }, result = "int64" },
  { a = "int32", b = "int64", inner = "float64", inner_as_float = { a = "nearest", b = "nearest" }, result = "int64" },
]
"""
_WRITTEN: str = """
form = "Floor"

[[requirement]]
warehouse = "databricks"
features = ["floor"]
sql = "floor(a / DIVISOR)"
operation = "round a floating-point number into a BIGINT"
operands = [{ operation = "divide floating-point numbers", operands = ["a", "DIVISOR"], on_zero = "error", past = "infinity or zero" }]
rounding = "down"
constant_type = "int32"
types = [
  { a = "FIRST", inner = "float64", inner_as_float = { a = "nearest", "DIVISOR" = "nearest" }, result = "int64" },
]
"""
_FLOOR, _DIVIDE, _SMALL = parse_requirements(_FILE)
_LARGEST: str = "9223372036854775807"
_SMALLEST: str = "-9223372036854775808"
_END: Row = ("9.223372036854776e+18",)


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("the end itself", _FLOOR, _END, _LARGEST, True),
        OwnFloatTestCase("one below the end", _FLOOR, _END, "9223372036854775806", False),
        OwnFloatTestCase("infinity", _FLOOR, ("inf",), _LARGEST, True),
        OwnFloatTestCase("minus infinity", _FLOOR, ("-inf",), _SMALLEST, True),
        OwnFloatTestCase("NaN", _FLOOR, ("nan",), "0", True),
        OwnFloatTestCase("NULL", _FLOOR, (None,), "0", False),
        OwnFloatTestCase("below zero", _FLOOR, ("-0.5",), "-1", True),
        OwnFloatTestCase("toward zero", _FLOOR, ("-0.5",), "0", False),
        OwnFloatTestCase(
            "divided after becoming floating point",
            _DIVIDE,
            ("9007199254740995", "3"),
            "3002399751580332",
            True,
        ),
        OwnFloatTestCase(
            "divided exactly", _DIVIDE, ("9007199254740995", "3"), "3002399751580331", False
        ),
        OwnFloatTestCase("a quotient past the end", _DIVIDE, (_SMALLEST, "-1"), _LARGEST, True),
        OwnFloatTestCase(
            "a divide by zero", _DIVIDE, (_LARGEST, "0"), {"error": "division by zero"}, True
        ),
        OwnFloatTestCase("an end for a divide by zero", _DIVIDE, (_LARGEST, "0"), _LARGEST, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_number_rounded_into_a_bigint_when_checked_then_it_stops_at_the_ends(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found == test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase("both at the end", _FLOOR, _END, _LARGEST, _LARGEST, [], "exact"),
        FloatRowTestCase(
            "one below it", _FLOOR, _END, _LARGEST, "9223372036854775806", [], "wrong"
        ),
        FloatRowTestCase(
            "a failure", _FLOOR, _END, _LARGEST, {"error": "out of range"}, [], "wrong"
        ),
        FloatRowTestCase("NULL", _FLOOR, _END, _LARGEST, None, [], "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_an_end_of_a_bigint_when_compared_then_every_digit_counts(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        BigintEndsTestCase("64 bits can", _DIVIDE, 64, "possible", True),
        BigintEndsTestCase("64 bits cannot", _DIVIDE, 64, "never", False),
        BigintEndsTestCase("32 bits cannot", _SMALL, 32, "never", True),
        BigintEndsTestCase("32 bits can", _SMALL, 32, "possible", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_quotient_when_read_then_the_tree_says_whether_it_reaches_the_ends(
    test_case: BigintEndsTestCase,
) -> None:
    tree: dict[str, Any] = bigint_tree(bits=test_case.bits, ends=test_case.ends)
    found: bool = is_expected(tree=tree, requirement=test_case.requirement)
    assert found == test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        WrittenDivisorTestCase("half of 64 bits", "int64", "2", "never"),
        WrittenDivisorTestCase("minus half of 64 bits", "int64", "-2", "never"),
        WrittenDivisorTestCase("all of 64 bits", "int64", "1", "possible"),
        WrittenDivisorTestCase("64 bits with the other sign", "int64", "-1", "possible"),
        WrittenDivisorTestCase("half of 64 unsigned bits", "uint64", "2", "possible"),
        WrittenDivisorTestCase("half of 128 bits", "int128", "2", "possible"),
        WrittenDivisorTestCase("32 bits", "int32", "1", "never"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_written_divisor_when_divided_then_the_first_number_decides_about_the_ends(
    test_case: WrittenDivisorTestCase,
) -> None:
    written: str = _WRITTEN.replace("DIVISOR", test_case.divisor).replace("FIRST", test_case.first)
    requirement: Requirement = parse_requirements(written)[0]
    assert isinstance(requirement.asks, Step)
    found: str = bigint_ends(step=requirement.asks, requirement=requirement)
    assert found == test_case.expected_ends
