"""Where ClickHouse's gcd and lcm fail although there is an answer, and what may stand there."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.common_answered import is_common_answered
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from tests.unit.scripts.form_progress._test_types import AnsweredTestCase, FloatCheckTestCase

_FILE: str = """
form = "Greatest common divisor"

[[requirement]]
warehouse = "clickhouse"
features = ["gcd"]
sql = "small gcd"
operation = "greatest common divisor"
operands = ["a", "b"]
fails = "on zero and the type's limits"
types = [{ a = "int8", b = "int8", result = "int16" }]

[[requirement]]
warehouse = "clickhouse"
features = ["gcd"]
sql = "gcd"
operation = "greatest common divisor"
operands = ["a", "b"]
fails = "on zero and the type's limits"
types = [{ a = "int64", b = "int32", result = "int64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["gcd"]
sql = "unsigned gcd"
operation = "greatest common divisor"
operands = ["a", "b"]
fails = "on zero and the type's limits"
types = [{ a = "uint64", b = "uint64", result = "uint64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["lcm"]
sql = "lcm"
operation = "lowest common multiple"
operands = ["a", "b"]
past = "wraps"
fails = "on zero and the type's limits"
types = [{ a = "int64", b = "int64", result = "int64" }]

[[requirement]]
warehouse = "duckdb"
features = ["gcd"]
sql = "DuckDB's gcd"
operation = "greatest common divisor"
operands = ["a", "b"]
types = [{ a = "int64", b = "int64", result = "int64" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_ZERO: dict[str, str] = {"error": "division by zero"}
_RANGE: dict[str, str] = {"error": "out of range"}
_LARGEST: str = "9223372036854775807"
_SMALLEST: str = "-9223372036854775808"
_PAST_SIGNED: str = "9223372036854775808"


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("never below zero", "gcd", ("-12", "18"), "6", True),
        FloatCheckTestCase("the sign is not kept", "gcd", ("-12", "-18"), "-6", False),
        FloatCheckTestCase("zero fails", "gcd", ("0", "5"), _ZERO, True),
        FloatCheckTestCase("zero has no answer there", "gcd", ("0", "5"), "5", False),
        FloatCheckTestCase("zero comes before the limits", "gcd", ("0", "-1"), _RANGE, False),
        FloatCheckTestCase("the smallest over -1", "small gcd", ("-128", "-1"), _RANGE, True),
        FloatCheckTestCase("and turned round", "small gcd", ("-1", "-128"), _RANGE, True),
        FloatCheckTestCase("but not beside 1", "small gcd", ("-128", "1"), "1", True),
        FloatCheckTestCase("an unexplained failure", "small gcd", ("-128", "1"), _RANGE, False),
        FloatCheckTestCase("the largest of 64 bits", "gcd", (_LARGEST, "7"), _RANGE, True),
        FloatCheckTestCase("the other side's own limit", "gcd", ("6", "2147483647"), "1", True),
        FloatCheckTestCase("no limits unsigned", "unsigned gcd", (_LARGEST, "7"), "7", True),
        FloatCheckTestCase("NULL never fails", "gcd", (None, "0"), None, True),
        FloatCheckTestCase(
            "a multiple wraps", "lcm", ("4611686018427387904", "3"), "-4611686018427387904", True
        ),
        FloatCheckTestCase(
            "the right one is not its own",
            "lcm",
            ("4611686018427387904", "3"),
            "13835058055282163712",
            False,
        ),
        FloatCheckTestCase("DuckDB answers on zero", "DuckDB's gcd", ("0", "5"), "5", True),
        FloatCheckTestCase("zero and zero", "DuckDB's gcd", ("0", "0"), "0", True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_common_divisor_when_its_own_warehouse_answers_then_only_measured_failures_are_right(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true


@pytest.mark.parametrize(
    "test_case",
    (
        AnsweredTestCase("the right number", "duckdb", "gcd", ("0", "5"), "5", True),
        AnsweredTestCase("a wrong number", "duckdb", "gcd", ("0", "5"), "0", False),
        AnsweredTestCase("NULL", "duckdb", "gcd", ("0", "5"), None, False),
        AnsweredTestCase("zero for a multiple", "duckdb", "lcm", ("0", _SMALLEST), "0", True),
        AnsweredTestCase("its own failure", "duckdb", "gcd", ("0", "5"), _ZERO, False),
        AnsweredTestCase("no room", "duckdb", "gcd", (_SMALLEST, "0"), _RANGE, True),
        AnsweredTestCase("no room either", "postgres", "gcd", (_SMALLEST, "0"), _RANGE, True),
        AnsweredTestCase("nor in BIGINT", "databricks", "gcd", (_SMALLEST, "0"), _RANGE, True),
        AnsweredTestCase("19 digits hold it", "snowflake", "gcd", (_SMALLEST, "0"), _RANGE, False),
        AnsweredTestCase(
            "19 digits hold a multiple", "snowflake", "lcm", (_SMALLEST, "-1"), _RANGE, False
        ),
        AnsweredTestCase("but not 20", "snowflake", "lcm", (_SMALLEST, "3"), _RANGE, True),
        AnsweredTestCase("room for 128", "duckdb", "small gcd", ("-128", "-1"), _RANGE, False),
        AnsweredTestCase(
            "20 digits, unsigned", "postgres", "unsigned gcd", ("0", _PAST_SIGNED), _RANGE, False
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_failure_when_another_warehouse_answers_then_only_the_exact_number_or_no_room_is_right(
    test_case: AnsweredTestCase,
) -> None:
    found: bool = is_common_answered(
        requirement=_REQUIREMENTS[test_case.sql],
        row=test_case.row,
        theirs=test_case.theirs,
        target=test_case.target,
    )
    assert found is test_case.expected_answered
