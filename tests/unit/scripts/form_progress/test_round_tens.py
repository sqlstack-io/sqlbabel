"""What a 64-bit floating-point column rounded to hundreds gives, by the number and by a text."""

from __future__ import annotations

from typing import Any

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.constants import KNOWN_DIFFERENCE, WRONG
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase, OwnFloatTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_FILE: str = """
form = "Round"

[[requirement]]
warehouse = "databricks"
features = ["round"]
sql = "round(a, -2)"
operation = "round a floating-point number to tens"
operands = ["a"]
digits = -2
rounding = "half away from zero"
rule = "a text of the number"
zero = "has no sign"
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "bigquery"
features = ["round"]
sql = "ROUND(a, -2)"
operation = "round a floating-point number to tens"
operands = ["a"]
digits = -2
rounding = "half away from zero"
rule = "the exact number"
zero = "keeps its sign"
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "bigquery"
features = ["round"]
sql = "ROUND(a, -1)"
operation = "round a floating-point number to tens"
operands = ["a"]
digits = -1
rounding = "half away from zero"
rule = "the exact number"
zero = "keeps its sign"
types = [{ a = "int64", as_float = { a = "nearest" }, result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["round"]
sql = "abs(round(a, -2))"
operation = "absolute value of a floating-point number"
operands = [{ operation = "round a floating-point number to tens", operands = ["a"], digits = -2, rounding = "half away from zero", rule = "a text of the number", zero = "has no sign" }]
types = [{ a = "float64", inner = "float64", result = "float64" }]
"""
_BY_TEXT, _BY_NUMBER, _WHOLE, _INSIDE = parse_requirements(_FILE)
# The number is 49359451915980648, below the half that its text sits on.
_BESIDE_HALF: str = "4.935945191598065e16"
_DOWN: str = "4.93594519159806e16"
_UP: str = "4.93594519159807e16"
_HALVES: list[str] = ["halves of a floating-point number rounded to decimals"]
_DOUBLE: dict[str, Any] = {"float": 64}


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("the text goes up", _BY_TEXT, (_BESIDE_HALF,), _UP, True),
        OwnFloatTestCase("the text not down", _BY_TEXT, (_BESIDE_HALF,), _DOWN, False),
        OwnFloatTestCase("the number goes down", _BY_NUMBER, (_BESIDE_HALF,), _DOWN, True),
        OwnFloatTestCase("the number not up", _BY_NUMBER, (_BESIDE_HALF,), _UP, False),
        OwnFloatTestCase("no sign on a zero", _BY_TEXT, ("-49",), "0", True),
        OwnFloatTestCase(
            "a whole number becomes floating point first",
            _WHOLE,
            ("9007199254741005",),
            "9007199254741000",
            True,
        ),
        OwnFloatTestCase(
            "not rounded before", _WHOLE, ("9007199254741005",), "9007199254741010", False
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_number_beside_a_half_when_its_own_warehouse_rounds_it_then_only_its_rule_is_right(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "each by its own rule",
            _BY_TEXT,
            (_BESIDE_HALF,),
            _UP,
            _DOWN,
            _HALVES,
            KNOWN_DIFFERENCE,
            "snowflake",
        ),
        FloatRowTestCase(
            "the same answer, so one is wrong",
            _BY_TEXT,
            (_BESIDE_HALF,),
            _UP,
            _UP,
            _HALVES,
            WRONG,
            "postgres",
        ),
        FloatRowTestCase(
            "a difference without its name",
            _BY_TEXT,
            (_BESIDE_HALF,),
            _UP,
            _DOWN,
            [],
            WRONG,
            "snowflake",
        ),
        FloatRowTestCase(
            "both the same away from a half, under the name",
            _BY_TEXT,
            ("149",),
            "100",
            "100",
            _HALVES,
            KNOWN_DIFFERENCE,
            "postgres",
        ),
        FloatRowTestCase(
            "DuckDB rounds the shortest text",
            _BY_TEXT,
            (_BESIDE_HALF,),
            _UP,
            _UP,
            _HALVES,
            KNOWN_DIFFERENCE,
            "duckdb",
        ),
        FloatRowTestCase(
            "ClickHouse does not round the number",
            _BY_TEXT,
            (_BESIDE_HALF,),
            _UP,
            _DOWN,
            _HALVES,
            WRONG,
            "clickhouse",
        ),
        FloatRowTestCase(
            "the same answer without the name",
            _BY_TEXT,
            (_BESIDE_HALF,),
            _UP,
            _UP,
            [],
            WRONG,
            "duckdb",
        ),
        FloatRowTestCase(
            "the same answer with more around it",
            _INSIDE,
            (_BESIDE_HALF,),
            _UP,
            _UP,
            _HALVES,
            WRONG,
            "duckdb",
        ),
        FloatRowTestCase(
            "a zero that gains a sign",
            _BY_TEXT,
            ("-49",),
            "0",
            "-0",
            _HALVES,
            WRONG,
            "postgres",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_text_rounded_as_a_number_when_judged_then_each_side_must_follow_its_rule(
    test_case: FloatRowTestCase,
) -> None:
    assert direction_of(test_case=test_case, column=_DOUBLE) == test_case.expected_outcome
