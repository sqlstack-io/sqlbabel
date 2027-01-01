"""When NULL may stand for a whole number that DuckDB's TRY found too large for its type."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.null_when_large import is_null_when_large
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase, TooLargeTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_ENTRY: str = '\n[[requirement]]\nwarehouse = "duckdb"\nfeatures = ["f"]\n'
_ROUNDED: str = 'digits = -1\nrounding = "half away from zero"\npast = "NULL"\n'
_PAIR: str = 'types = [{ a = "int64", b = "int64", past = "NULL", result = "int64" }]\n'
_ROUND, _ROUND_SUM, _DIVISOR, _MULTIPLE, _BEFORE_SAFE, _BESIDE_COLUMN = parse_requirements(
    'form = "Floor"\n'
    + _ENTRY
    + 'sql = "TRY(round(a, -1))"\noperation = "round a whole number"\noperands = ["a"]\n'
    + _ROUNDED
    + 'types = [{ a = "int64", result = "int64" }]\n'
    + _ENTRY
    + 'sql = "round(a + 1, -1)"\noperation = "round a whole number"\nconstant_type = "int64"\n'
    'operands = [{ operation = "add whole numbers", operands = ["a", "1"] }]\n'
    + _ROUNDED
    + 'types = [{ a = "int64", inner = "int64", result = "int64" }]\n'
    + _ENTRY
    + 'sql = "TRY(gcd(a, b))"\noperation = "greatest common divisor"\noperands = ["a", "b"]\n'
    + _PAIR
    + _ENTRY
    + 'sql = "TRY(lcm(a, b))"\noperation = "lowest common multiple"\noperands = ["a", "b"]\n'
    + _PAIR
    + _ENTRY
    + 'sql = "(a + 1) + TRY(a + 1)"\noperation = "add whole numbers"\nconstant_type = "int64"\n'
    'operands = [{ operation = "add whole numbers", operands = ["a", "1"] }, '
    '{ operation = "add whole numbers", operands = ["a", "1"], past = "NULL" }]\n'
    'types = [{ a = "int64", inner = "int64", result = "int64" }]\n'
    + _ENTRY
    + 'sql = "(a + 1) + b"\noperation = "add whole numbers"\nconstant_type = "int64"\n'
    'operands = [{ operation = "add whole numbers", operands = ["a", "1"] }, "b"]\n'
    'types = [{ a = "int64", b = "int64", inner = "int64", result = "int64" }]\n'
)
_LARGEST: str = "9223372036854775807"
_LOWEST: str = "-9223372036854775808"
_PAST: str = "9223372036854775808"
_TOO_LARGE: Answer = {"error": "out of range"}
_TYPE: str = "answer too large for its type"


def _is_excused(*, requirement: Requirement, test_case: TooLargeTestCase) -> bool:
    return is_null_when_large(
        requirement=requirement, row=test_case.row, pair=(test_case.own, test_case.theirs)
    )


@pytest.mark.parametrize(
    "test_case",
    (
        TooLargeTestCase("it fails", ("9223372036854775805",), None, _TOO_LARGE, True),
        TooLargeTestCase("right", ("9223372036854775805",), None, "9223372036854775810", True),
        TooLargeTestCase("one off", ("9223372036854775805",), None, "9223372036854775811", False),
        TooLargeTestCase("just fits", ("9223372036854775804",), None, _TOO_LARGE, False),
        TooLargeTestCase(
            "a number that fits", ("9223372036854775804",), None, "9223372036854775800", False
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_whole_rounding_when_compared_then_only_one_too_large_excuses_it(
    test_case: TooLargeTestCase,
) -> None:
    found: bool = _is_excused(requirement=_ROUND, test_case=test_case)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        TooLargeTestCase("the sum itself is too large", (_LARGEST,), None, _TOO_LARGE, False),
        TooLargeTestCase("its number", (_LARGEST,), None, "9223372036854775810", False),
        TooLargeTestCase("only the rounding is", ("9223372036854775804",), None, _TOO_LARGE, True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_sum_inside_a_safe_rounding_when_too_large_then_the_rounding_does_not_excuse_it(
    test_case: TooLargeTestCase,
) -> None:
    found: bool = _is_excused(requirement=_ROUND_SUM, test_case=test_case)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        TooLargeTestCase("it fails", (_LOWEST, "0"), None, _TOO_LARGE, True),
        TooLargeTestCase("right", (_LOWEST, "0"), None, _PAST, True),
        TooLargeTestCase("the lowest number", (_LOWEST, "0"), None, _LOWEST, False),
        TooLargeTestCase("one that fits", (_LOWEST, "-2"), None, _TOO_LARGE, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_common_divisor_when_compared_then_only_one_too_large_excuses_it(
    test_case: TooLargeTestCase,
) -> None:
    found: bool = _is_excused(requirement=_DIVISOR, test_case=test_case)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        TooLargeTestCase("it fails", (_LOWEST, "-1"), None, _TOO_LARGE, True),
        TooLargeTestCase("right", (_LOWEST, "-1"), None, _PAST, True),
        TooLargeTestCase("wrapped round", (_LOWEST, "-1"), None, _LOWEST, False),
        TooLargeTestCase("one that fits", (_LARGEST, "-1"), None, _LARGEST, False),
        TooLargeTestCase("beside zero", (_LOWEST, "0"), None, _TOO_LARGE, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_common_multiple_when_compared_then_only_one_too_large_excuses_it(
    test_case: TooLargeTestCase,
) -> None:
    found: bool = _is_excused(requirement=_MULTIPLE, test_case=test_case)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "BigQuery must fail",
            _BEFORE_SAFE,
            (_LARGEST,),
            _TOO_LARGE,
            None,
            [_TYPE],
            "wrong",
            "bigquery",
        ),
        FloatRowTestCase(
            "PostgreSQL must fail",
            _BEFORE_SAFE,
            (_LARGEST,),
            _TOO_LARGE,
            None,
            [_TYPE],
            "wrong",
            "postgres",
        ),
        FloatRowTestCase(
            "ClickHouse must fail",
            _BEFORE_SAFE,
            (_LARGEST,),
            _TOO_LARGE,
            None,
            [_TYPE],
            "wrong",
            "clickhouse",
        ),
        FloatRowTestCase(
            "BigQuery fails",
            _BEFORE_SAFE,
            (_LARGEST,),
            _TOO_LARGE,
            _TOO_LARGE,
            [_TYPE],
            "exact",
            "bigquery",
        ),
        FloatRowTestCase(
            "Snowflake holds the sum",
            _BEFORE_SAFE,
            (_LARGEST,),
            _TOO_LARGE,
            None,
            [_TYPE],
            "overflow_differs",
            "snowflake",
        ),
        FloatRowTestCase(
            "a NULL column may still hide it",
            _BESIDE_COLUMN,
            (_LARGEST, None),
            _TOO_LARGE,
            None,
            [_TYPE],
            "overflow_differs",
            "bigquery",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_failure_beside_a_safe_step_when_a_target_gives_null_then_it_must_hold_that_number(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"whole": [64, True]})
    assert found == test_case.expected_outcome
