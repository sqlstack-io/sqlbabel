"""An answer that floating point does not hold, which some warehouses fail for and others give."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.float_row import float_row
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import OwnOverflowTestCase

_FILE: str = """
form = "Overflow"

[[requirement]]
warehouse = "snowflake"
features = ["power"]
sql = "power"
operation = "power"
operands = ["a", "b"]
past = "infinity or zero"
zero_to_negative = "error"
negative_to_fraction = "error"
one_to_nan = "1"
nan_to_zero = "1"
measured_max_ulps = 1
measured_max_ulps_near_one = 1
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["multiply"]
sql = "a * b"
operation = "multiply floating-point numbers"
operands = ["a", "b"]
past = "infinity or zero"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "bigquery"
features = ["safe"]
sql = "safe a * b"
operation = "multiply floating-point numbers"
operands = ["a", "b"]
past = "NULL or zero"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["divide"]
sql = "a / b"
operation = "divide floating-point numbers"
operands = ["a", "b"]
on_zero = "infinity or NaN"
past = "infinity or zero"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "snowflake"
features = ["divide"]
sql = "a / b, fails on 0"
operation = "divide floating-point numbers"
operands = ["a", "b"]
on_zero = "error"
past = "infinity or zero"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "snowflake"
features = ["negate"]
sql = "-(a * b)"
operation = "negate a floating-point number"
operands = [{ operation = "multiply floating-point numbers", operands = ["a", "b"], past = "infinity or zero" }]
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]

[[requirement]]
warehouse = "bigquery"
features = ["safe"]
sql = "safe a * b, plus a"
operation = "add floating-point numbers"
operands = [{ operation = "multiply floating-point numbers", operands = ["a", "b"], past = "NULL or zero" }, "a"]
past = "error or zero"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_FAILED: Answer = {"error": "out of range"}
_OVER: tuple[str, str] = ("3.0", "1.7976931348623157e+308")
_UNDER: tuple[str, str] = ("0.1", "5e-324")
_SPLIT: tuple[str, str] = ("1.0", "5e-324")
_BY_ZERO: tuple[str, str] = ("1.0", "0.0")
_ALLOWED: str = "known_difference"


@pytest.mark.parametrize(
    "test_case",
    (
        OwnOverflowTestCase("a power fails", "power", _OVER, "inf", _FAILED, _ALLOWED, "postgres"),
        OwnOverflowTestCase("not infinity", "power", _OVER, "inf", "inf", "wrong", "postgres"),
        OwnOverflowTestCase("and on BigQuery", "power", _OVER, "inf", "inf", "wrong", "bigquery"),
        OwnOverflowTestCase("but not on DuckDB", "power", _OVER, "inf", _FAILED, "wrong", "duckdb"),
        OwnOverflowTestCase("which gives it", "power", _OVER, "inf", "inf", "exact", "duckdb"),
        OwnOverflowTestCase("too small", "a * b", _UNDER, "0.0", _FAILED, _ALLOWED, "postgres"),
        OwnOverflowTestCase("not 0 there", "a * b", _UNDER, "0.0", "0", "wrong", "postgres"),
        OwnOverflowTestCase("0 on BigQuery", "a * b", _UNDER, "0.0", "0", "exact", "bigquery"),
        OwnOverflowTestCase("no failure", "a * b", _UNDER, "0.0", _FAILED, "wrong", "bigquery"),
        OwnOverflowTestCase(
            "a safe step is plain on PostgreSQL",
            "safe a * b",
            _UNDER,
            "0.0",
            _FAILED,
            _ALLOWED,
            "postgres",
        ),
        OwnOverflowTestCase(
            "and gives 0 on Snowflake", "safe a * b", _UNDER, "0.0", _FAILED, "wrong", "snowflake"
        ),
        OwnOverflowTestCase(
            "a divide that allows 0 on BigQuery", "a / b", _SPLIT, "inf", "inf", "exact", "bigquery"
        ),
        OwnOverflowTestCase(
            "never fails there", "a / b", _SPLIT, "inf", _FAILED, "wrong", "bigquery"
        ),
        OwnOverflowTestCase(
            "one that does not allow it fails",
            "a / b, fails on 0",
            _SPLIT,
            "inf",
            _FAILED,
            _ALLOWED,
            "bigquery",
        ),
        OwnOverflowTestCase(
            "0 itself is no limit", "a / b", _BY_ZERO, "inf", "inf", "exact", "postgres"
        ),
        OwnOverflowTestCase(
            "nor is infinity", "a * b", ("inf", "3.0"), "inf", "inf", "exact", "postgres"
        ),
        OwnOverflowTestCase(
            "a step inside fails", "-(a * b)", _OVER, "-inf", _FAILED, _ALLOWED, "bigquery"
        ),
        OwnOverflowTestCase(
            "whatever is around it", "-(a * b)", _OVER, "-inf", "-inf", "wrong", "bigquery"
        ),
        OwnOverflowTestCase(
            "a safe step fails there", "safe a * b", _OVER, None, _FAILED, _ALLOWED, "postgres"
        ),
        OwnOverflowTestCase(
            "and is never NULL", "safe a * b", _OVER, None, None, "wrong", "postgres"
        ),
        OwnOverflowTestCase(
            "nor inside another", "safe a * b, plus a", _OVER, None, None, "wrong", "postgres"
        ),
        OwnOverflowTestCase(
            "which fails too", "safe a * b, plus a", _OVER, None, _FAILED, _ALLOWED, "postgres"
        ),
        OwnOverflowTestCase(
            "a safe step is NULL on DuckDB", "safe a * b", _OVER, None, None, "exact", "duckdb"
        ),
        OwnOverflowTestCase(
            "and never fails there", "safe a * b", _OVER, None, _FAILED, "wrong", "duckdb"
        ),
        OwnOverflowTestCase(
            "NULL that is put in stays NULL",
            "safe a * b",
            (None, "3.0"),
            None,
            None,
            "exact",
            "postgres",
        ),
        OwnOverflowTestCase(
            "a plain step is never NULL", "a * b", _OVER, "inf", None, "wrong", "postgres"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_step_past_the_limits_when_judged_then_only_the_targets_own_way_is_right(
    test_case: OwnOverflowTestCase,
) -> None:
    found: str = float_row(
        requirement=_REQUIREMENTS[test_case.sql],
        row=test_case.row,
        pair=(test_case.own, test_case.theirs),
        differences=[
            "last digits of a power",
            "outside what floating point holds",
            "NULL for an answer too large",
        ],
        target_warehouse=test_case.target,
    )
    assert found == test_case.expected_verdict
