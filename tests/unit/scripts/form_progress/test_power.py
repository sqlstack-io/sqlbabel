"""A floating-point power, whose last digits warehouses do not agree on."""

from __future__ import annotations

import sys

import pytest

from scripts.form_progress._helpers.floats import float_answer
from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.float_row import float_row
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement, WorkedFloat
from scripts.form_progress.types import Row
from tests.unit.scripts.form_progress._test_types import (
    ExtremeRowTestCase,
    PowerDigitsTestCase,
    PowerTestCase,
    SameAnswerTestCase,
)

_FILE: str = """
form = "Power"

[[requirement]]
warehouse = "postgres"
features = ["power"]
sql = "fails"
operation = "power"
operands = ["a", "b"]
zero_to_negative = "error"
zero_to_minus_infinity = "infinity"
negative_to_fraction = "error"
minus_infinity_to_fraction = "infinity"
negative_to_nan = "NaN"
one = "1"
past = "error"
measured_max_ulps = 1
measured_max_ulps_near_one = 1
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "duckdb"
features = ["power"]
sql = "answers"
operation = "power"
operands = ["a", "b"]
zero_to_negative = "infinity"
zero_to_minus_infinity = "infinity"
negative_to_fraction = "NaN"
minus_infinity_to_fraction = "infinity"
negative_to_nan = "NaN"
one = "NaN"
past = "infinity or zero"
measured_max_ulps = 1
measured_max_ulps_near_one = 1
types = [{ a = "float64", b = "float64", result = "float64" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_FAILS: str = "fails"
_ANSWERS: str = "answers"
_ZERO: frozenset[str] = frozenset({"zero to a negative power"})
_INVALID: frozenset[str] = frozenset({"invalid power of a negative base"})
_NONE: frozenset[str] = frozenset()
# How far apart neighbouring 64-bit numbers are just above 1, and just above 8.
_STEP: float = 2.0**-52
_STEP_AT_EIGHT: float = 2.0**-49
# Within the 1/16 of 1 where ClickHouse is further off, with a square that 64 bits hold exactly.
_NEAR_ONE: Row = ("1.03125", "2")
_SQUARED: float = 1.0634765625


@pytest.mark.parametrize(
    "test_case",
    (
        PowerTestCase("0 to -1 fails", _FAILS, ("0", "-1"), "None", _ZERO),
        PowerTestCase("0 to -1", _ANSWERS, ("0", "-1"), "inf", _NONE),
        PowerTestCase("-0 to an odd one", _ANSWERS, ("-0.0", "-3"), "-inf", _NONE),
        PowerTestCase("-0 to an even one", _ANSWERS, ("-0.0", "-2"), "inf", _NONE),
        PowerTestCase("0 to minus infinity", _FAILS, ("0", "-inf"), "inf", _NONE),
        PowerTestCase("-8 to a half is NaN", _ANSWERS, ("-8", "0.5"), "nan", _NONE),
        PowerTestCase("-8 to a half fails", _FAILS, ("-8", "0.5"), "None", _INVALID),
        PowerTestCase("-8 to 3 is not", _FAILS, ("-8", "3"), "-512.0", _NONE),
        PowerTestCase("1 to NaN", _FAILS, ("1", "nan"), "1.0", _NONE),
        PowerTestCase("1 to NaN is NaN", _ANSWERS, ("1", "nan"), "nan", _NONE),
        PowerTestCase("NaN to 0", _ANSWERS, ("nan", "0"), "1.0", _NONE),
        PowerTestCase("the smallest number", _ANSWERS, ("2", "-1074"), "5e-324", _NONE),
        PowerTestCase("too small", _ANSWERS, ("2", "-1076"), "0.0", _NONE),
    ),
    ids=lambda case: case.description,
)
def test_given_a_power_when_worked_out_then_each_special_case_follows_its_own_setting(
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
        PowerDigitsTestCase("equal", ("2", "3"), 8.0, "clickhouse", "exact"),
        PowerDigitsTestCase(
            "ClickHouse two steps off", ("2", "3"), 8 + 2 * _STEP_AT_EIGHT, "clickhouse", "known"
        ),
        PowerDigitsTestCase(
            "ClickHouse three steps off", ("2", "3"), 8 + 3 * _STEP_AT_EIGHT, "clickhouse", "wrong"
        ),
        PowerDigitsTestCase(
            "another two steps off", ("2", "3"), 8 + 2 * _STEP_AT_EIGHT, "snowflake", "wrong"
        ),
        PowerDigitsTestCase(
            "ClickHouse near 1, 89 steps off",
            _NEAR_ONE,
            _SQUARED + 89 * _STEP,
            "clickhouse",
            "known",
        ),
        PowerDigitsTestCase(
            "ClickHouse near 1, 90 steps off",
            _NEAR_ONE,
            _SQUARED + 90 * _STEP,
            "clickhouse",
            "wrong",
        ),
        PowerDigitsTestCase(
            "another near 1, two steps off", _NEAR_ONE, _SQUARED + 2 * _STEP, "snowflake", "wrong"
        ),
        PowerDigitsTestCase("1 to 3, a step off", ("1", "3"), 1 + _STEP, "clickhouse", "wrong"),
        PowerDigitsTestCase("0 to 0, a step off", ("0", "0"), 1 + _STEP, "clickhouse", "wrong"),
        PowerDigitsTestCase("NaN to 0, a step off", ("nan", "0"), 1 + _STEP, "clickhouse", "wrong"),
        PowerDigitsTestCase("2 to 0, a step off", ("2", "0"), 1 + _STEP, "clickhouse", "wrong"),
        PowerDigitsTestCase(
            "one step off, but not named", ("2", "3"), 8 + _STEP_AT_EIGHT, "clickhouse", "wrong", ()
        ),
        PowerDigitsTestCase("the other sign", ("2", "3"), -8.0, "clickhouse", "wrong"),
        PowerDigitsTestCase("0 for a tiny one", ("2", "-1074"), 0.0, "clickhouse", "wrong"),
        PowerDigitsTestCase(
            "the largest number for infinity",
            ("10", "400"),
            sys.float_info.max,
            "clickhouse",
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_two_answers_to_a_power_when_compared_then_only_the_measured_steps_are_allowed(
    test_case: PowerDigitsTestCase,
) -> None:
    requirement: Requirement = _REQUIREMENTS[_ANSWERS]
    own: str = repr(float_answer(requirement=requirement, row=test_case.row).number)
    outcome: str = float_row(
        requirement=requirement,
        row=test_case.row,
        pair=(own, repr(test_case.theirs)),
        differences=[*test_case.differences],
        target_warehouse=test_case.target,
    )
    assert outcome.startswith(test_case.expected_outcome)


@pytest.mark.parametrize(
    "test_case",
    (
        SameAnswerTestCase("both right", _ANSWERS, _NEAR_ONE, repr(_SQUARED), "exact"),
        SameAnswerTestCase(
            "both off by what only the source may be",
            _ANSWERS,
            _NEAR_ONE,
            repr(_SQUARED + 89 * _STEP),
            "wrong",
        ),
        SameAnswerTestCase(
            "both fail as they must",
            _FAILS,
            ("0", "-1"),
            {"error": "zero to a negative power"},
            "exact",
        ),
        SameAnswerTestCase("both NULL where it must fail", _FAILS, ("0", "-1"), None, "wrong"),
        SameAnswerTestCase("both NULL for NULL", _FAILS, (None, "-1"), None, "exact"),
    ),
    ids=lambda case: case.description,
)
def test_given_the_same_answer_twice_when_compared_then_it_must_still_be_right_for_the_target(
    test_case: SameAnswerTestCase,
) -> None:
    outcome: str = float_row(
        requirement=_REQUIREMENTS[test_case.sql],
        row=test_case.row,
        pair=(test_case.answer, test_case.answer),
        differences=["last digits of a power"],
        target_warehouse="duckdb",
    )
    assert outcome == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        ExtremeRowTestCase("-0 to an odd power", _ANSWERS, ("-0.0", "-3")),
        ExtremeRowTestCase("1 to NaN", _ANSWERS, ("1", "nan")),
        ExtremeRowTestCase("minus infinity to a fraction", _ANSWERS, ("-inf", "-1.5")),
        ExtremeRowTestCase(
            "near 1 to a huge power", _ANSWERS, ("0.9999999594421511", "16372565217.0")
        ),
        ExtremeRowTestCase("the edge of near 1", _ANSWERS, ("1.0625", "10722.5")),
        ExtremeRowTestCase("just past that edge", _ANSWERS, ("1.0625000000000002", "10722.5")),
    ),
    ids=lambda case: case.description,
)
def test_given_a_power_when_rows_are_asked_for_then_special_and_hard_ones_are(
    test_case: ExtremeRowTestCase,
) -> None:
    rows: tuple[Row, ...] = required_rows(_REQUIREMENTS[test_case.sql])
    assert test_case.expected_row in rows
