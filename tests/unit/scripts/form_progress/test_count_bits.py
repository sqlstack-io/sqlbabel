"""How many bits of a whole number are 1, in the width the warehouse writes it in first."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from tests.unit.scripts.form_progress._test_types import FloatCheckTestCase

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
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}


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
