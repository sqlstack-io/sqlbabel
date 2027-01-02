"""What a remainder of two floating-point numbers counts as, by each of its two rules."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress._helpers.trees import is_expected
from scripts.form_progress.main.judging.float_row import float_row
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.types import Answer, Row
from tests.unit.scripts.form_progress._test_types import (
    FloatRowTestCase,
    NestedTestCase,
    OwnFloatTestCase,
    QuotientRowTestCase,
)

_FILE: str = """
form = "Remainder"

[[requirement]]
warehouse = "duckdb"
features = ["percent"]
sql = "a % b"
operation = "remainder of floating-point numbers"
operands = ["a", "b"]
rule = "exact"
on_zero = "NaN"
past = "never"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "snowflake"
features = ["percent"]
sql = "a % b"
operation = "remainder of floating-point numbers"
operands = ["a", "b"]
rule = "divided"
on_zero = "error"
past = "infinity or zero"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["percent"]
sql = "a % (-8)"
operation = "remainder of floating-point numbers"
operands = ["a", "-8"]
rule = "exact"
on_zero = "error"
past = "never"
constant_type = "int32"
types = [{ a = "float64", as_float = { "-8" = "nearest" }, result = "float64" }]

[[requirement]]
warehouse = "duckdb"
features = ["percent"]
sql = "a % b"
operation = "remainder of floating-point numbers"
operands = ["a", "b"]
rule = "exact"
on_zero = "NaN"
past = "never"
types = [{ a = "float32", b = [2, 1], as_float = { b = "nearest" }, result = "float32" }]

[[requirement]]
warehouse = "duckdb"
features = ["percent"]
sql = "a % 2.00000001"
operation = "remainder of floating-point numbers"
operands = ["a", "2.00000001"]
rule = "exact"
on_zero = "NaN"
past = "never"
constant_type = [9, 8]
types = [{ a = "float32", as_float = { "2.00000001" = "nearest" }, result = "float32" }]

[[requirement]]
warehouse = "databricks"
features = ["pmod"]
sql = "pmod(a, b)"
operation = "remainder of floating-point numbers"
operands = ["a", "b"]
rule = "exact, plus the divisor below zero"
on_zero = "error"
past = "never"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["positive"]
sql = "positiveModulo(a, b)"
operation = "remainder of floating-point numbers"
operands = ["a", "b"]
rule = "divided, plus the divisor's size below zero"
on_zero = "NaN"
past = "infinity or zero"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["positive"]
sql = "positiveModulo(z, l)"
operation = "remainder of floating-point numbers"
columns = ["z", "l"]
operands = ["z", "l"]
rule = "divided"
on_zero = "NaN"
past = "infinity or zero"
types = [{ z = "uint64", l = "float64", as_float = { z = "nearest" }, result = "float64" }]
"""
_EXACT, _DIVIDED, _BY_EIGHT, _SINGLE, _NEAR_TWO, _PMOD, _POSITIVE, _UNSIGNED = parse_requirements(
    _FILE
)
_LIMITS: list[str] = ["outside what floating point holds"]
_OUT_OF_RANGE: Answer = {"error": "out of range"}
_BY_ZERO: Answer = {"error": "division by zero"}
_SIZE: str = "1.7976931348623157e308"
_LOWEST: str = f"-{_SIZE}"
_NEXT: str = "-1.7976931348623155e308"
# 1e17 is 1 less than a multiple of 11. The quotient has no room for that, so the steps leave 16.
_LONG_QUOTIENT: Row = ("1e17", "11")
# The quotient is rounded up, and its multiple of the divisor is past the largest number.
_LARGE_MULTIPLE: Row = ("1.7976931348623157e308", "835.9293388159498")


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("no digit is lost", _EXACT, _LONG_QUOTIENT, "10.0", True),
        OwnFloatTestCase("digits lost by an exact one", _EXACT, _LONG_QUOTIENT, "16.0", False),
        OwnFloatTestCase("a rounded quotient", _DIVIDED, _LONG_QUOTIENT, "16.0", True),
        OwnFloatTestCase("no digit lost by steps", _DIVIDED, _LONG_QUOTIENT, "10.0", False),
        OwnFloatTestCase("the dividend's sign", _EXACT, ("-7", "2"), "-1.0", True),
        OwnFloatTestCase("the divisor's sign", _EXACT, ("-7", "2"), "1.0", False),
        OwnFloatTestCase("zero with its sign", _EXACT, ("-6", "2"), "-0.0", True),
        OwnFloatTestCase("zero that lost it", _EXACT, ("-6", "2"), "0.0", False),
        OwnFloatTestCase("a zero from taking away", _DIVIDED, ("-6", "2"), "0.0", True),
        OwnFloatTestCase("one that kept a sign", _DIVIDED, ("-6", "2"), "-0.0", False),
        OwnFloatTestCase("by infinity", _EXACT, ("1", "Infinity"), "1.0", True),
        OwnFloatTestCase("infinity in the steps", _DIVIDED, ("1", "Infinity"), "nan", True),
        OwnFloatTestCase("infinity ignored", _DIVIDED, ("1", "Infinity"), "1.0", False),
        OwnFloatTestCase("NaN on zero", _EXACT, ("1", "0"), "nan", True),
        OwnFloatTestCase("an error on zero", _DIVIDED, ("1", "0"), _BY_ZERO, True),
        OwnFloatTestCase("0.1 in 32 bits", _SINGLE, ("1", "0.1"), "0.09999998658895493", True),
        OwnFloatTestCase("0.1 in 64", _SINGLE, ("1", "0.1"), "0.09999999999999995", False),
        OwnFloatTestCase("NULL over zero", _DIVIDED, (None, "0"), None, True),
        OwnFloatTestCase("pmod moved up", _PMOD, ("-5", "3"), "1.0", True),
        OwnFloatTestCase("pmod not moved up", _PMOD, ("-5", "3"), "-2.0", False),
        OwnFloatTestCase("pmod by a divisor below zero", _PMOD, ("-5", "-3"), "-2.0", True),
        OwnFloatTestCase("pmod by its size", _PMOD, ("-5", "-3"), "1.0", False),
        OwnFloatTestCase("pmod whose sum is a multiple", _PMOD, ("-1", "-1e308"), "-0.0", True),
        OwnFloatTestCase("pmod whose sum is too large", _PMOD, ("-1e308", "-1.7e308"), "nan", True),
        OwnFloatTestCase("moved up by the size", _POSITIVE, ("-5", "-3"), "1.0", True),
        OwnFloatTestCase("moved up by the divisor", _POSITIVE, ("-5", "-3"), "-5.0", False),
        OwnFloatTestCase("far below zero", _POSITIVE, ("1e308", "1e-300"), "-inf", True),
        OwnFloatTestCase("the lowest divisor", _POSITIVE, ("-1", _LOWEST), _OUT_OF_RANGE, True),
        OwnFloatTestCase("an answer there", _POSITIVE, ("-1", _LOWEST), _SIZE, False),
        OwnFloatTestCase("NULL there", _POSITIVE, ("-1", _LOWEST), None, False),
        OwnFloatTestCase("zero over the lowest", _POSITIVE, ("0", _LOWEST), "0.0", True),
        OwnFloatTestCase("itself over it", _POSITIVE, (_LOWEST, _LOWEST), "0.0", True),
        OwnFloatTestCase("a failure above it", _POSITIVE, ("1", _LOWEST), _OUT_OF_RANGE, False),
        OwnFloatTestCase("the next divisor", _POSITIVE, ("-1", _NEXT), _NEXT[1:], True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_remainder_when_checked_then_it_is_what_its_own_rule_gives(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        QuotientRowTestCase("an answer just below zero, not moved up", ("77", "0.07")),
        QuotientRowTestCase("the largest number the column holds", ("18446744073709551615", "7.5")),
        QuotientRowTestCase("one past what floating point holds", ("9007199254740993", "2.5")),
    ),
    ids=lambda case: case.description,
)
def test_given_an_unsigned_dividend_under_another_name_when_tested_then_the_row_is_asked(
    test_case: QuotientRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_UNSIGNED)


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "the other rule under a name", _DIVIDED, _LONG_QUOTIENT, "16", "10", _LIMITS, "wrong"
        ),
        FloatRowTestCase(
            "a quotient too large, which fails there",
            _DIVIDED,
            ("1", "5e-324"),
            "-inf",
            _OUT_OF_RANGE,
            _LIMITS,
            "known_difference",
        ),
        FloatRowTestCase(
            "the same without a name",
            _DIVIDED,
            ("1", "5e-324"),
            "-inf",
            _OUT_OF_RANGE,
            [],
            "wrong",
        ),
        FloatRowTestCase(
            "an answer where the lowest divisor must fail",
            _POSITIVE,
            ("-1", _LOWEST),
            _OUT_OF_RANGE,
            _SIZE,
            _LIMITS,
            "wrong",
        ),
        FloatRowTestCase(
            "NULL where the lowest divisor must fail",
            _POSITIVE,
            ("-1", _LOWEST),
            _OUT_OF_RANGE,
            None,
            _LIMITS,
            "wrong",
        ),
        FloatRowTestCase(
            "a multiple too large, which fails on BigQuery",
            _DIVIDED,
            _LARGE_MULTIPLE,
            "-inf",
            _OUT_OF_RANGE,
            _LIMITS,
            "known_difference",
            "bigquery",
        ),
        FloatRowTestCase(
            "a failure inside the limits",
            _DIVIDED,
            ("7", "2"),
            "1",
            _OUT_OF_RANGE,
            _LIMITS,
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_two_remainders_when_compared_then_only_a_step_past_the_limits_is_excused(
    test_case: FloatRowTestCase,
) -> None:
    outcome: str = float_row(
        requirement=test_case.requirement,
        row=test_case.row,
        pair=(test_case.own, test_case.theirs),
        differences=test_case.differences,
        target_warehouse=test_case.target,
    )
    assert outcome == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        NestedTestCase("the divisor's own power", {}, True),
        NestedTestCase("another power", {"divisor_exponent": 2}, False),
        NestedTestCase("no power", {"divisor_exponent": None}, False),
        NestedTestCase("the other rule", {"rule": "divided"}, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_written_divisor_when_its_tree_names_another_power_then_it_is_not_expected(
    test_case: NestedTestCase,
) -> None:
    tree: dict[str, object] = {
        "operation": "remainder of floating-point numbers",
        "rule": "exact",
        "divisor_exponent": 3,
        "on_zero": "error",
        "past": "never",
        "result": "float64",
        "operands": [
            {"column": "a"},
            {
                "operation": "number as floating point",
                "value": "int32",
                "rule": "nearest",
                "result": "float64",
                "operands": [{"integer": "-8"}],
            },
        ],
    }
    found: bool = is_expected(tree=tree | test_case.tree, requirement=_BY_EIGHT)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        NestedTestCase("2 in 32 bits", {"divisor_exponent": 1}, True),
        NestedTestCase("no power, as in 64 bits", {"divisor_exponent": None}, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_divisor_just_above_two_when_used_in_32_bits_then_its_tree_names_two(
    test_case: NestedTestCase,
) -> None:
    tree: dict[str, object] = {
        "operation": "remainder of floating-point numbers",
        "rule": "exact",
        "on_zero": "NaN",
        "past": "never",
        "result": "float32",
        "operands": [
            {"column": "a"},
            {
                "operation": "number as floating point",
                "value": [9, 8],
                "rule": "nearest",
                "result": "float32",
                "operands": [{"unscaled": "200000001", "scale": 8}],
            },
        ],
    }
    found: bool = is_expected(tree=tree | test_case.tree, requirement=_NEAR_TWO)
    assert found is test_case.expected_match
