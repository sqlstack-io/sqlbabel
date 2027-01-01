"""How many bits of a whole number are 1, in the width the warehouse writes it in first."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from tests.unit.scripts.form_progress._test_types import FloatCheckTestCase, FloatRowTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_FILE: str = """
form = "Count the 1 bits in a number"

[[requirement]]
warehouse = "duckdb"
features = ["bit_count"]
sql = "in its own 32"
operation = "count of the 1 bits"
operands = ["a"]
counted = 32
types = [{ a = "int32", result = "int8" }]

[[requirement]]
warehouse = "databricks"
features = ["bit_count"]
sql = "in 64"
operation = "count of the 1 bits"
operands = ["a"]
counted = 64
types = [{ a = "int32", result = "int32" }]

[[requirement]]
warehouse = "postgres"
features = ["bit_count"]
sql = "in the lowest 8"
operation = "count of the 1 bits"
operands = ["a"]
counted = 8
types = [{ a = "int32", result = "int64" }]

[[requirement]]
warehouse = "postgres"
features = ["bit_count"]
sql = "of a sum"
operation = "count of the 1 bits"
operands = [{ operation = "add whole numbers", operands = ["a", "a"] }]
counted = 8
types = [{ a = "int32", inner = "int32", result = "int64" }]

[[requirement]]
warehouse = "duckdb"
features = ["bit_count"]
sql = "a sum's"
operation = "count of the 1 bits"
operands = [{ operation = "add whole numbers", operands = ["a", "b"] }]
counted = 32
types = [{ a = "int32", b = "int32", inner = "int32", result = "int8" }]

[[requirement]]
warehouse = "duckdb"
features = ["bit_count"]
sql = "beside a sum"
operation = "add whole numbers"
operands = [{ operation = "count of the 1 bits", operands = ["a"], counted = 32 }, "b"]
types = [{ a = "int32", b = "int32", inner = "int8", result = "int32" }]

[[requirement]]
warehouse = "clickhouse"
features = ["bitCount"]
sql = "half a sum's"
operation = "count of the 1 bits"
operands = [
  { operation = "whole-number divide", on_zero = "error even for NULL", operands = [
    { operation = "add whole numbers", operands = ["a", "b"], past = "wraps" },
    "2",
  ] },
]
constant_type = "uint8"
counted = 64
types = [{ a = "uint64", b = "uint64", innermost = "uint64", inner = "uint64", result = "uint8" }]

[[requirement]]
warehouse = "clickhouse"
features = ["bitCount"]
sql = "beside a sum that wraps"
operation = "add whole numbers"
past = "wraps"
operands = [{ operation = "count of the 1 bits", operands = ["a"], counted = 64 }, "b"]
types = [{ a = "uint64", b = "uint64", inner = "uint8", result = "uint64" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_PAST: dict[str, str] = {"error": "out of range"}
_NAMED: list[str] = ["answer too large for its type"]
_SUM: Requirement = _REQUIREMENTS["a sum's"]
_BESIDE: Requirement = _REQUIREMENTS["beside a sum"]
_HALF: Requirement = _REQUIREMENTS["half a sum's"]
_BESIDE_WRAP: Requirement = _REQUIREMENTS["beside a sum that wraps"]
_WRAPPED: list[str] = ["ClickHouse answer that wrapped round"]
_LARGEST_64: str = "18446744073709551615"
_NEXT_64: str = "18446744073709551616"
_LARGEST: str = "2147483647"
_NEXT: str = "2147483648"


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("above zero", "in 64", ("7",), "3", True),
        FloatCheckTestCase("-1 in its own type", "in its own 32", ("-1",), "32", True),
        FloatCheckTestCase("-1 is not widened there", "in its own 32", ("-1",), "64", False),
        FloatCheckTestCase("-1 widened first", "in 64", ("-1",), "64", True),
        FloatCheckTestCase("the smallest", "in its own 32", ("-2147483648",), "1", True),
        FloatCheckTestCase("the smallest widened", "in 64", ("-2147483648",), "33", True),
        FloatCheckTestCase("higher bits are left out", "in the lowest 8", ("511",), "8", True),
        FloatCheckTestCase("and below zero", "in the lowest 8", ("-256",), "0", True),
        FloatCheckTestCase("NULL stays", "in 64", (None,), None, True),
        FloatCheckTestCase("NULL is not zero", "in 64", (None,), "0", False),
        FloatCheckTestCase("the largest sum", "of a sum", ("1073741823",), "7", True),
        FloatCheckTestCase("one too large fails", "of a sum", ("1073741824",), _PAST, True),
        FloatCheckTestCase("and has no bits", "of a sum", ("1073741824",), "0", False),
        FloatCheckTestCase("the lowest sum", "of a sum", ("-1073741824",), "0", True),
        FloatCheckTestCase("one below it has none", "of a sum", ("-1073741825",), "7", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_bit_count_when_its_own_warehouse_answers_then_only_the_stated_width_is_right(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase("both fail", _SUM, (_LARGEST, "1"), _PAST, _PAST, _NAMED, "exact"),
        FloatRowTestCase(
            "a count of a number that does not fit",
            _SUM,
            (_LARGEST, "1"),
            _PAST,
            "1",
            _NAMED,
            "wrong",
        ),
        FloatRowTestCase("the largest is counted", _SUM, (_LARGEST, "0"), "31", "31", [], "exact"),
        FloatRowTestCase(
            "a sum of the count is still a number",
            _BESIDE,
            ("1", _LARGEST),
            _PAST,
            _NEXT,
            _NAMED,
            "overflow_differs",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_sum_too_large_when_a_target_counts_its_bits_then_it_is_wrong(
    test_case: FloatRowTestCase,
) -> None:
    outcome: str = direction_of(test_case=test_case, column={"whole": [32, True]})
    assert outcome == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "a target fails",
            _HALF,
            ("1", _LARGEST_64),
            "0",
            _PAST,
            _WRAPPED,
            "known_difference",
        ),
        FloatRowTestCase(
            "a count of the sum that did not wrap",
            _HALF,
            ("1", _LARGEST_64),
            "0",
            "1",
            _WRAPPED,
            "wrong",
        ),
        FloatRowTestCase(
            "the largest sum is counted",
            _HALF,
            ("0", _LARGEST_64),
            "63",
            "63",
            _WRAPPED,
            "known_difference",
        ),
        FloatRowTestCase(
            "a sum of the count may still be the right number",
            _BESIDE_WRAP,
            ("1", _LARGEST_64),
            "0",
            _NEXT_64,
            _WRAPPED,
            "known_difference",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_sum_that_wraps_when_a_target_counts_its_bits_then_only_a_failure_is_right(
    test_case: FloatRowTestCase,
) -> None:
    outcome: str = direction_of(test_case=test_case, column={"whole": [64, False]})
    assert outcome == test_case.expected_outcome
