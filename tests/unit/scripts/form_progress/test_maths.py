"""Maths functions, whose last digits warehouses do not agree on."""

from __future__ import annotations

import math

import pytest

from scripts.form_progress._helpers.floats import float_answer
from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.float_row import float_row
from scripts.form_progress.models import Requirement, WorkedFloat
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import (
    LargestPairTestCase,
    LargestTestCase,
    MathsGapTestCase,
    MathsStepsTestCase,
    OwnOverflowTestCase,
    PastTheTopTestCase,
    PowerTestCase,
    SameLargestTestCase,
)

_FILE: str = """
form = "Maths"

[[requirement]]
warehouse = "databricks"
features = ["hypot"]
sql = "hypot"
operation = "long side of a right triangle"
operands = ["a", "b"]
past = "infinity or zero"
measured_max_ulps = 2
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["log1p"]
sql = "log or NULL"
operation = "logarithm of 1 plus a number"
operands = ["a"]
minus_one_and_below = "NULL"
past = "infinity or zero"
measured_max_ulps = 1
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["log1p"]
sql = "log or NaN"
operation = "logarithm of 1 plus a number"
operands = ["a"]
minus_one_and_below = "minus infinity or NaN"
past = "infinity or zero"
measured_max_ulps = 1
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["sec"]
sql = "sec"
operation = "secant"
operands = ["a"]
past = "infinity or zero"
measured_max_ulps = 2
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["csc"]
sql = "csc"
operation = "cosecant"
operands = ["a"]
at_zero = "infinity"
past = "infinity or zero"
measured_max_ulps = 2
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "bigquery"
features = ["csc"]
sql = "csc fails"
operation = "cosecant"
operands = ["a"]
at_zero = "error"
past = "error"
measured_max_ulps = 2
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["erf"]
sql = "erf"
operation = "error function"
operands = ["a"]
past = "infinity or zero"
measured_max_ulps = 1
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["erfc"]
sql = "erfc"
operation = "1 less the error function"
operands = ["a"]
past = "infinity or zero"
measured_max_ulps = 3
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "duckdb"
features = ["gamma"]
sql = "gamma"
operation = "gamma"
operands = ["a"]
at_pole = "infinity or NaN"
past = "infinity or zero"
measured_max_ulps = 6
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "postgres"
features = ["gamma fails"]
sql = "gamma fails"
operation = "gamma"
operands = ["a"]
at_pole = "error"
past = "error"
measured_max_ulps = 9
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "duckdb"
features = ["log gamma"]
sql = "log gamma"
operation = "logarithm of gamma"
operands = ["a"]
at_pole = "infinity"
past = "infinity or zero"
measured_max_ulps = 3
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "postgres"
features = ["log gamma fails"]
sql = "log gamma fails"
operation = "logarithm of gamma"
operands = ["a"]
at_pole = "error"
past = "error"
measured_max_ulps = 3
types = [{ a = "float64", result = "float64" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_NONE: frozenset[str] = frozenset()
_ZERO: frozenset[str] = frozenset({"division by zero"})
_RANGE: frozenset[str] = frozenset({"out of range"})
# These times 2 to the power 700, whose squares are past the largest 64-bit number.
_THREE, _FOUR, _FIVE = (repr(size * 2.0**700) for size in (3, 4, 5))
_DIGITS: list[str] = ["last digits of a maths function"]
_LIMITS: list[str] = ["outside what floating point holds"]
_BOTH: list[str] = [*_DIGITS, *_LIMITS]
_MAX: str = "1.7976931348623157e308"
_FAILED: Answer = {"error": "out of range"}
_ALLOWED: str = "known_difference"
_POSTGRES: str = "postgres"
_BELOW: str = "1.7976931348623155e308"


@pytest.mark.parametrize(
    "test_case",
    (
        PowerTestCase("3, 4 and 5", "hypot", ("-3", "4"), "5.0", _NONE),
        PowerTestCase("no square is too large", "hypot", (_THREE, _FOUR), _FIVE, _NONE),
        PowerTestCase("the answer is too large", "hypot", ("1.7e308", "1.7e308"), "inf", _NONE),
        PowerTestCase("infinity beside NaN", "hypot", ("nan", "-inf"), "inf", _NONE),
        PowerTestCase("a number beside NaN", "hypot", ("nan", "0"), "nan", _NONE),
        PowerTestCase("a tiny number is its own", "log or NULL", ("1e-20",), "1e-20", _NONE),
        PowerTestCase("-0 keeps its sign", "log or NULL", ("-0.0",), "-0.0", _NONE),
        PowerTestCase("-1 is NULL", "log or NULL", ("-1",), "None", _NONE),
        PowerTestCase("-1 is minus infinity", "log or NaN", ("-1",), "-inf", _NONE),
        PowerTestCase("below -1 is NaN", "log or NaN", ("-1.5",), "nan", _NONE),
        PowerTestCase("no turn", "sec", ("0",), "1.0", _NONE),
        PowerTestCase("an endless turn", "sec", ("inf",), "nan", _NONE),
        PowerTestCase("the pole below zero", "csc", ("-0.0",), "-inf", _NONE),
        PowerTestCase("the pole fails", "csc fails", ("0",), "None", _ZERO),
        PowerTestCase("past the pole's edge", "csc", ("-1e-310",), "-inf", _NONE),
        PowerTestCase("which fails too", "csc fails", ("-1e-310",), "-inf", _RANGE),
        PowerTestCase("the area to a half", "erf", ("0.5",), "0.5204998778130465", _NONE),
        PowerTestCase("all of the area", "erf", ("-inf",), "-1.0", _NONE),
        PowerTestCase("-0 has no area", "erf", ("-0.0",), "-0.0", _NONE),
        PowerTestCase("the rest beyond 1", "erfc", ("1",), "0.15729920705028513", _NONE),
        PowerTestCase("no rest is left", "erfc", ("28",), "0.0", _NONE),
        PowerTestCase("the rest is all", "erfc", ("-inf",), "2.0", _NONE),
        PowerTestCase("the root of pi", "gamma", ("0.5",), "1.772453850905516", _NONE),
        PowerTestCase("below zero", "gamma", ("-0.5",), "-3.544907701811032", _NONE),
        PowerTestCase("the factorial of 4", "gamma", ("5",), "24.0", _NONE),
        PowerTestCase("a zero keeps its sign", "gamma", ("-0.0",), "-inf", _NONE),
        PowerTestCase("a whole number below zero", "gamma", ("-3",), "nan", _NONE),
        PowerTestCase("which fails elsewhere", "gamma fails", ("-3",), "None", _RANGE),
        PowerTestCase("too large", "gamma", ("172",), "inf", _NONE),
        PowerTestCase("which also fails", "gamma fails", ("172",), "inf", _RANGE),
        PowerTestCase("too small, below zero", "gamma", ("-180.5",), "-0.0", _NONE),
        PowerTestCase("its logarithm", "log gamma", ("-0.5",), "1.2655121234846454", _NONE),
        PowerTestCase("the logarithm of 1", "log gamma", ("2",), "0.0", _NONE),
        PowerTestCase("the logarithm at a pole", "log gamma", ("-3",), "inf", _NONE),
        PowerTestCase("the pole's failure", "log gamma fails", ("0",), "None", _RANGE),
        PowerTestCase("minus infinity never fails", "log gamma fails", ("-inf",), "inf", _NONE),
    ),
    ids=lambda case: case.description,
)
def test_given_a_maths_function_when_worked_out_then_its_rules_hold(
    test_case: PowerTestCase,
) -> None:
    found: WorkedFloat = float_answer(requirement=_REQUIREMENTS[test_case.sql], row=test_case.row)
    assert (repr(found.number), found.errors) == (
        test_case.expected_answer,
        test_case.expected_errors,
    )


@pytest.mark.parametrize(
    "test_case",
    (
        MathsStepsTestCase("an ordinary angle", "sec", "2", "snowflake", 2),
        MathsStepsTestCase("just below 10^12", "sec", "3.157272672070141e+116", "duckdb", 2),
        MathsStepsTestCase("from 10^12", "sec", "1.8745193231428786e+75", "duckdb", 10),
        MathsStepsTestCase("from 10^13", "csc", "5.692994544489613e+247", "duckdb", 60),
        MathsStepsTestCase("from 10^14", "sec", "5.999452148678163e+284", "snowflake", 800),
        MathsStepsTestCase("from 10^15", "csc", "8.095985741369106e+37", "duckdb", 7_500),
        MathsStepsTestCase("from 10^16", "sec", "6.123038577885125e+65", "duckdb", 42_000),
        MathsStepsTestCase("from 10^17", "sec", "-1.5986289000543612e+74", "duckdb", 150_000),
        MathsStepsTestCase(
            "stored on Databricks", "sec", "1.5986289000543612e+74", "databricks", 150_000
        ),
        MathsStepsTestCase("elsewhere", "sec", "1.5986289000543612e+74", "postgres", 2),
        MathsStepsTestCase("a tiny angle", "csc", "1e-17", "duckdb", 2),
        MathsStepsTestCase("a logarithm on ClickHouse", "log or NULL", "0.3", "clickhouse", 1),
        MathsStepsTestCase("an area", "erf", "0.3", "postgres", 1),
        MathsStepsTestCase("the rest of one", "erfc", "0.3", "postgres", 3),
        MathsStepsTestCase("gamma on DuckDB", "gamma", "4.5", "clickhouse", 6),
        MathsStepsTestCase("gamma on PostgreSQL", "gamma", "4.5", "postgres", 9),
        MathsStepsTestCase("the logarithm above zero", "log gamma", "4.5", "clickhouse", 3),
    ),
    ids=lambda case: case.description,
)
def test_given_an_answer_beside_the_exact_one_when_judged_then_only_the_measured_steps_are_allowed(
    test_case: MathsStepsTestCase,
) -> None:
    requirement: Requirement = _REQUIREMENTS[test_case.sql]
    exact: float | None = float_answer(requirement=requirement, row=(test_case.number,)).number
    assert exact is not None
    found: list[str] = [
        float_row(
            requirement=requirement,
            row=(test_case.number,),
            pair=(repr(exact), repr(exact + steps * math.ulp(exact))),
            differences=_DIGITS,
            target_warehouse=test_case.target,
        )
        for steps in (test_case.expected_steps, test_case.expected_steps + 1)
    ]
    assert found == ["known_difference", "wrong"]


@pytest.mark.parametrize(
    "test_case",
    (
        MathsGapTestCase(
            "beside a root, across zero", "-2.4570247382208006", 2.9e-13, "known_difference"
        ),
        MathsGapTestCase("further from it", "-2.4570247382208006", 3.1e-13, "wrong"),
        MathsGapTestCase("ClickHouse's own beside a pole", "-126.00000000000001", 2.03, "wrong"),
        MathsGapTestCase("no gap above zero", "4.5", 2.9e-13, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_logarithm_of_gamma_when_judged_then_only_below_zero_a_small_gap_is_allowed(
    test_case: MathsGapTestCase,
) -> None:
    requirement: Requirement = _REQUIREMENTS["log gamma"]
    exact: float | None = float_answer(requirement=requirement, row=(test_case.number,)).number
    assert exact is not None
    found: list[str] = [
        float_row(
            requirement=requirement,
            row=(test_case.number,),
            pair=(repr(exact), repr(exact + gap)),
            differences=_DIGITS,
            target_warehouse="postgres",
        )
        for gap in (test_case.gap, -test_case.gap)
    ]
    assert found == [test_case.expected_verdict] * 2


@pytest.mark.parametrize(
    "test_case",
    (
        LargestTestCase("half a step past it", "hypot", ("2e300", _MAX), "duckdb", _BOTH, True),
        LargestTestCase("the other way round", "hypot", (_MAX, "2e300"), "duckdb", _BOTH, True),
        LargestTestCase(
            "one side below zero", "hypot", ("-" + _MAX, "2e300"), "duckdb", _BOTH, True
        ),
        LargestTestCase("1.3 steps, within 2", "hypot", (_MAX, "3e300"), "duckdb", _BOTH, True),
        LargestTestCase("1.3 steps, past 1", "hypot", (_MAX, "3e300"), "postgres", _BOTH, False),
        LargestTestCase("2.2 steps, past 2", "hypot", (_MAX, "4e300"), "duckdb", _BOTH, False),
        LargestTestCase("far past it", "hypot", (_MAX, _MAX), "duckdb", _BOTH, False),
        LargestTestCase(
            "the limits are not named", "hypot", (_MAX, "2e300"), "duckdb", _DIGITS, False
        ),
        LargestTestCase(
            "the digits are not named", "hypot", (_MAX, "2e300"), "duckdb", _LIMITS, False
        ),
        LargestTestCase("an infinite side", "hypot", ("inf", "2e300"), "duckdb", _BOTH, False),
        LargestTestCase("another function", "csc", ("5e-324",), "duckdb", _BOTH, False),
    ),
    ids=lambda case: case.description,
)
def test_given_the_largest_number_beside_infinity_when_judged_then_only_a_near_long_side_is_allowed(
    test_case: LargestTestCase,
) -> None:
    found: str = float_row(
        requirement=_REQUIREMENTS[test_case.sql],
        row=test_case.row,
        pair=("inf", _MAX),
        differences=test_case.differences,
        target_warehouse=test_case.target,
    )
    assert (found == "known_difference") is test_case.expected_allowed


@pytest.mark.parametrize(
    "test_case",
    (
        LargestPairTestCase(
            "a number below the largest", ("inf", _BELOW), (_MAX, "2e300"), "wrong"
        ),
        LargestPairTestCase("minus the largest", ("inf", "-" + _MAX), (_MAX, "2e300"), "wrong"),
        LargestPairTestCase("NULL", ("inf", None), (_MAX, "2e300"), "wrong"),
        LargestPairTestCase("NaN", ("inf", "nan"), (_MAX, "2e300"), "wrong"),
        LargestPairTestCase("an early infinity", (_MAX, "inf"), (_MAX, "1.8e300"), "wrong"),
        LargestPairTestCase("both stop half a step early", (_MAX, _MAX), (_MAX, "2e300"), "exact"),
        LargestPairTestCase("both stop far too early", (_MAX, _MAX), (_MAX, "4e300"), "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_long_side_near_the_largest_number_when_judged_then_nothing_else_passes(
    test_case: LargestPairTestCase,
) -> None:
    found: str = float_row(
        requirement=_REQUIREMENTS["hypot"],
        row=test_case.row,
        pair=test_case.pair,
        differences=_BOTH,
        target_warehouse="duckdb",
    )
    assert found == test_case.expected_verdict


@pytest.mark.parametrize(
    "test_case",
    (
        PastTheTopTestCase("infinity on DuckDB", "duckdb", (_MAX, _MAX), "inf", "exact"),
        PastTheTopTestCase("a made-up failure on DuckDB", "duckdb", (_MAX, _MAX), _FAILED, "wrong"),
        PastTheTopTestCase("and on Snowflake", "snowflake", (_MAX, _MAX), _FAILED, "wrong"),
        PastTheTopTestCase("and just past the top", "postgres", (_MAX, "2e300"), _FAILED, "wrong"),
        PastTheTopTestCase("BigQuery fails", "bigquery", (_MAX, _MAX), _FAILED, "known_difference"),
        PastTheTopTestCase("BigQuery never gives it", "bigquery", (_MAX, _MAX), "inf", "wrong"),
        PastTheTopTestCase("but for an infinite side", "bigquery", ("inf", "1"), "inf", "exact"),
        PastTheTopTestCase("or stops at the top", "bigquery", (_MAX, "2e300"), _MAX, _ALLOWED),
        PastTheTopTestCase("NULL is never one", "duckdb", (_MAX, _MAX), None, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_long_side_past_the_top_when_judged_then_only_the_targets_own_overflow_is_right(
    test_case: PastTheTopTestCase,
) -> None:
    found: str = float_row(
        requirement=_REQUIREMENTS["hypot"],
        row=test_case.row,
        pair=("inf", test_case.answer),
        differences=_BOTH,
        target_warehouse=test_case.target,
    )
    assert found == test_case.expected_verdict


@pytest.mark.parametrize(
    "test_case",
    (
        SameLargestTestCase("both are named", "postgres", _BOTH, "exact"),
        SameLargestTestCase("the limits are not named", "postgres", _DIGITS, "wrong"),
        SameLargestTestCase("the digits are not named", "postgres", _LIMITS, "wrong"),
        SameLargestTestCase("nothing is named", "postgres", [], "wrong"),
        SameLargestTestCase("the same warehouse again", "databricks", [], "exact"),
    ),
    ids=lambda case: case.description,
)
def test_given_two_long_sides_that_stop_at_the_top_when_judged_then_another_warehouse_names_it(
    test_case: SameLargestTestCase,
) -> None:
    found: str = float_row(
        requirement=_REQUIREMENTS["hypot"],
        row=(_MAX, "2e300"),
        pair=(_MAX, _MAX),
        differences=test_case.differences,
        target_warehouse=test_case.target,
    )
    assert found == test_case.expected_verdict


@pytest.mark.parametrize(
    "test_case",
    (
        OwnOverflowTestCase(
            "DuckDB gives infinity", "gamma fails", (_MAX,), _FAILED, "inf", _ALLOWED
        ),
        OwnOverflowTestCase("and never fails", "gamma fails", (_MAX,), _FAILED, _FAILED, "wrong"),
        OwnOverflowTestCase("nor for a log", "log gamma fails", (_MAX,), _FAILED, _FAILED, "wrong"),
        OwnOverflowTestCase("nor near zero", "gamma fails", ("-178.9",), _FAILED, _FAILED, "wrong"),
        OwnOverflowTestCase(
            "which gives -0", "gamma fails", ("-178.9",), _FAILED, "-0.0", _ALLOWED
        ),
        OwnOverflowTestCase("a pole does fail", "gamma fails", ("-3",), _FAILED, _FAILED, "exact"),
        OwnOverflowTestCase(
            "PostgreSQL fails", "gamma", (_MAX,), "inf", _FAILED, _ALLOWED, _POSTGRES
        ),
        OwnOverflowTestCase("not infinity", "gamma", (_MAX,), "inf", "inf", "wrong", _POSTGRES),
        OwnOverflowTestCase(
            "nor for its log", "log gamma", (_MAX,), "inf", "inf", "wrong", _POSTGRES
        ),
        OwnOverflowTestCase("nor -0", "gamma", ("-178.9",), "-0.0", "-0.0", "wrong", _POSTGRES),
        OwnOverflowTestCase("infinity's own", "gamma", ("inf",), "inf", "inf", "exact", _POSTGRES),
    ),
    ids=lambda case: case.description,
)
def test_given_a_gamma_past_the_limits_when_judged_then_only_the_targets_own_overflow_is_right(
    test_case: OwnOverflowTestCase,
) -> None:
    found: str = float_row(
        requirement=_REQUIREMENTS[test_case.sql],
        row=test_case.row,
        pair=(test_case.own, test_case.theirs),
        differences=_BOTH,
        target_warehouse=test_case.target,
    )
    assert found == test_case.expected_verdict
