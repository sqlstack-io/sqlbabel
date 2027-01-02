"""Divides cut to a whole number, and what they leave."""

from __future__ import annotations

from dataclasses import replace
from fractions import Fraction

import pytest

from scripts.form_progress._helpers.meaning import right_answer
from scripts.form_progress.main.judging.too_large_elsewhere import is_too_large_elsewhere
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Progress, Requirement, Step
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements.models import DecimalType, WholeType
from tests.unit.scripts.form_progress._test_types import (
    AnswersTestCase,
    QuotientLimitTestCase,
    QuotientRowTestCase,
    WholeDivideTestCase,
)
from tests.unit.scripts.form_progress.helpers import REQUIREMENT, TREE, progress

_INT: WholeType = WholeType(32, True)
_DIVIDE: str = "whole-number divide"
_REST: str = "remainder"
_OWN: str = "the dividend's"
_NEVER: str = "never negative"
_BOTH: str = "negative when both are"
_WRAPS: str = "negative when both are, or wraps"
_OUT_OF_RANGE: Answer = {"error": "out of range"}
_PMOD_NAMED: list[str] = ["Databricks pmod that wrapped round"]
_WIDE: DecimalType = DecimalType(38, 0)
_PMOD: Requirement = replace(
    REQUIREMENT,
    warehouse="databricks",
    asks=Step(
        operation=_REST,
        operands=("A", "B"),
        result=_INT,
        settings={"sign": _WRAPS, "on_zero": "error"},
    ),
    columns={"A": _INT, "B": _INT},
    answer_type=_INT,
)
_CUT: Requirement = replace(
    REQUIREMENT,
    warehouse="postgres",
    asks=Step(operation=_DIVIDE, operands=("A", "B"), result=_WIDE, settings={"on_zero": "error"}),
    columns={"A": _WIDE, "B": _WIDE},
    answer_type=_WIDE,
)
_BIGNUMERIC: Requirement = replace(
    _CUT,
    warehouse="bigquery",
    asks=Step(
        operation=_DIVIDE,
        operands=("A", "B"),
        result=DecimalType(76, 38),
        settings={"on_zero": "error"},
    ),
    columns={"A": _WIDE, "B": DecimalType(5, 2)},
    answer_type=DecimalType(76, 38),
)
_PRODUCT: Requirement = replace(
    _CUT,
    asks=Step(operation="multiply", operands=("A", "B"), result=DecimalType(77, 38), settings={}),
    columns={"A": DecimalType(77, 38), "B": _WIDE},
    answer_type=DecimalType(77, 38),
)
_CUT_OR_ZERO: Requirement = replace(
    _CUT,
    warehouse="clickhouse",
    asks=Step(
        operation=_DIVIDE,
        operands=("A", "B"),
        result=_INT,
        settings={"on_zero": "zero, also when too large"},
    ),
    columns={"A": _INT, "B": WholeType(8, True)},
    answer_type=_INT,
)
_LOWEST_BIGNUMERIC: str = decimal_text(steps=-(2**255), kind=DecimalType(77, 38))
_PAST_BIGNUMERIC: str = decimal_text(steps=2**255, kind=DecimalType(77, 38))
_MINUS_ONE_OVER_LOWEST: Row = ("-1", "-2147483648")


@pytest.mark.parametrize(
    "test_case",
    (
        WholeDivideTestCase("cut toward zero", _DIVIDE, None, ("-7", "2"), Fraction(-3)),
        WholeDivideTestCase("a decimal divisor", _DIVIDE, None, ("7", "0.4"), Fraction(17)),
        WholeDivideTestCase("the dividend's sign", _REST, _OWN, ("-7", "3"), Fraction(-1)),
        WholeDivideTestCase("not the divisor's", _REST, _OWN, ("7", "-3"), Fraction(1)),
        WholeDivideTestCase("moved up", _REST, _NEVER, ("-7", "3"), Fraction(2)),
        WholeDivideTestCase("moved up by the size", _REST, _NEVER, ("-7", "-3"), Fraction(2)),
        WholeDivideTestCase("a rest of zero stays", _REST, _NEVER, ("-6", "3"), Fraction(0)),
        WholeDivideTestCase("one negative", _REST, _BOTH, ("-7", "3"), Fraction(2)),
        WholeDivideTestCase("both negative", _REST, _BOTH, ("-7", "-3"), Fraction(-1)),
        WholeDivideTestCase(
            "right where it wraps", _REST, _WRAPS, _MINUS_ONE_OVER_LOWEST, Fraction(-1)
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_whole_divide_or_a_remainder_when_worked_out_then_its_sign_rule_is_followed(
    test_case: WholeDivideTestCase,
) -> None:
    step: Step = Step(
        operation=test_case.operation,
        operands=("A", "B"),
        result=_WIDE,
        settings={"sign": test_case.sign, "on_zero": "error"},
    )
    found: Fraction | None = right_answer(
        requirement=replace(REQUIREMENT, asks=step), row=test_case.row
    ).number
    assert found == test_case.expected_number


@pytest.mark.parametrize(
    "test_case",
    (
        AnswersTestCase("right elsewhere", "2147483647", "-1", _PMOD_NAMED, "known_difference"),
        AnswersTestCase("the same, not named", "2147483647", "-1", [], "wrong"),
        AnswersTestCase("a third number", "2147483647", "1", _PMOD_NAMED, "wrong"),
        AnswersTestCase("an error", "2147483647", _OUT_OF_RANGE, _PMOD_NAMED, "wrong"),
        AnswersTestCase("a wrong number wrapping cannot give", "5", "-1", _PMOD_NAMED, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_pmod_that_wrapped_when_compared_then_only_the_right_answer_may_differ(
    test_case: AnswersTestCase,
) -> None:
    right: dict[Row, Answer] = dict.fromkeys(required_rows(_PMOD), "0")
    found: Progress = progress(
        tree=TREE,
        own=right | {_MINUS_ONE_OVER_LOWEST: test_case.own},
        theirs=right | {_MINUS_ONE_OVER_LOWEST: test_case.theirs},
        differences=test_case.differences,
        requirement=_PMOD,
    )
    assert found.directions["databricks to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        QuotientLimitTestCase("33 digits on Snowflake", "snowflake", f"1{'0' * 32}", True),
        QuotientLimitTestCase("32 digits on Snowflake", "snowflake", "9" * 32, False),
        QuotientLimitTestCase("past a BIGINT on Databricks", "databricks", str(2**63), True),
        QuotientLimitTestCase("a BIGINT on Databricks", "databricks", str(2**63 - 1), False),
        QuotientLimitTestCase("the smallest BIGINT", "databricks", str(-(2**63)), False),
        QuotientLimitTestCase("one below it", "databricks", str(-(2**63) - 1), True),
        QuotientLimitTestCase("38 digits on DuckDB", "duckdb", "9" * 38, False),
        QuotientLimitTestCase("39 digits below zero", "duckdb", f"-1{'0' * 38}", True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_quotient_that_fails_elsewhere_when_judged_then_only_one_that_cannot_fit_is_excused(
    test_case: QuotientLimitTestCase,
) -> None:
    found: bool = is_too_large_elsewhere(
        requirement=_CUT,
        row=(test_case.dividend, "1"),
        pair=(test_case.dividend, _OUT_OF_RANGE),
        target=test_case.target,
    )
    assert found is test_case.expected_too_large


@pytest.mark.parametrize(
    "test_case",
    (
        QuotientRowTestCase("the first of 39 digits", ("1" + "0" * 36, "0.01")),
        QuotientRowTestCase("the last below it", ("9" * 36, "0.01")),
        QuotientRowTestCase("the first past a BIGINT", ("92233720368547759", "0.01")),
    ),
    ids=lambda case: case.description,
)
def test_given_a_quotient_type_when_rows_are_asked_for_then_both_sides_of_its_limit_are(
    test_case: QuotientRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_BIGNUMERIC)


@pytest.mark.parametrize(
    "test_case",
    (
        QuotientLimitTestCase("the smallest BIGNUMERIC", "bigquery", _LOWEST_BIGNUMERIC, False),
        QuotientLimitTestCase("above the largest", "bigquery", _PAST_BIGNUMERIC, True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_product_that_fails_on_bigquery_when_judged_then_its_smallest_number_is_not_excused(
    test_case: QuotientLimitTestCase,
) -> None:
    found: bool = is_too_large_elsewhere(
        requirement=_PRODUCT,
        row=(test_case.dividend, "1"),
        pair=(test_case.dividend, _OUT_OF_RANGE),
        target=test_case.target,
    )
    assert found is test_case.expected_too_large


@pytest.mark.parametrize(
    "test_case",
    (
        QuotientRowTestCase("the smallest over -1", ("-2147483648", "-1")),
        QuotientRowTestCase("one more", ("-2147483647", "-1")),
        QuotientRowTestCase("over -2", ("-2147483648", "-2")),
        QuotientRowTestCase("over zero", ("-2147483648", "0")),
        QuotientRowTestCase("over NULL", ("-2147483648", None)),
        QuotientRowTestCase("the divisor's own smallest over -1", ("-128", "-1")),
        QuotientRowTestCase("over the divisor's own smallest", ("-2147483648", "-128")),
        QuotientRowTestCase("NULL over -1", (None, "-1")),
    ),
    ids=lambda case: case.description,
)
def test_given_an_answer_for_the_smallest_number_when_rows_are_asked_for_then_its_neighbours_are(
    test_case: QuotientRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_CUT_OR_ZERO)
