"""When NULL may stand for a whole divide or a rounding too large for its type."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.null_when_large import is_null_when_large
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import (
    FloatRowTestCase,
    TooLargeTestCase,
)
from tests.unit.scripts.form_progress.helpers import direction_of

_ENTRY: str = '\n[[requirement]]\nwarehouse = "bigquery"\nfeatures = ["f"]\n'
_DIVIDE, _LONG_DIVIDE, _ROUND, _LONG_ROUND, _SUM, _PRODUCT, _MINUS = parse_requirements(
    'form = "Floor"\n'
    + _ENTRY
    + 'sql = "SAFE.DIV(a, b)"\noperation = "whole-number divide"\noperands = ["a", "b"]\n'
    'on_zero = "NULL, also when too large"\n'
    "types = [\n"
    '  { a = "int64", b = "int64", result = "int64" },\n'
    "  { a = [38, 0], b = [5, 2], result = [76, 38] },\n"
    "]\n"
    + _ENTRY
    + 'sql = "SAFE.ROUND(a, -1)"\noperation = "round"\noperands = ["a"]\ndigits = -1\n'
    'rounding = "half away from zero"\npast = "NULL"\n'
    "types = [{ a = [38, 9], result = [38, 9] }, { a = [38, 0], result = [76, 38] }]\n"
    + _ENTRY
    + 'sql = "a + b"\noperation = "add"\noperands = ["a", "b"]\n'
    "types = [{ a = [38, 0], b = [38, 0], result = [76, 38] }]\n"
    + _ENTRY
    + 'sql = "a * b"\noperation = "multiply"\noperands = ["a", "b"]\n'
    "types = [{ a = [38, 0], b = [5, 2], result = [76, 38] }]\n"
    + _ENTRY
    + 'sql = "-(a - b)"\noperation = "negate"\n'
    'operands = [{ operation = "subtract", operands = ["a", "b"] }]\n'
    "types = [{ a = [38, 0], b = [38, 0], inner = [76, 38] }]\n"
)
_LOWEST: str = "-9223372036854775808"
_PAST: str = "9223372036854775808"
_NINES: str = "9" * 29
_TOO_LARGE: Answer = {"error": "out of range"}
_LONG: str = "9" * 38
_LONGER: str = "1" + "0" * 38
_REST: str = str(2**127 - int(_LONG))
_LARGE: list[str] = ["answer too large for its type", "NULL for an answer too large"]
_DIFFER: str = "known_difference_and_overflow_differs"
_ALLOWED: str = "known_difference"


@pytest.mark.parametrize(
    "test_case",
    (
        TooLargeTestCase("it fails", (_LOWEST, "-1"), None, _TOO_LARGE, True),
        TooLargeTestCase("the right number", (_LOWEST, "-1"), None, _PAST, True),
        TooLargeTestCase("wrapped round", (_LOWEST, "-1"), None, _LOWEST, False),
        TooLargeTestCase("one that fits", (_LOWEST, "1"), None, _LOWEST, False),
        TooLargeTestCase("fails for one that fits", (_LOWEST, "1"), None, _TOO_LARGE, False),
        TooLargeTestCase("divided by zero", (_LOWEST, "0"), None, _TOO_LARGE, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_whole_divide_when_compared_then_only_one_too_large_excuses_it(
    test_case: TooLargeTestCase,
) -> None:
    pair: tuple[Answer, Answer] = (test_case.own, test_case.theirs)
    found: bool = is_null_when_large(requirement=_DIVIDE, row=test_case.row, pair=pair)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        TooLargeTestCase("it fails", (_NINES,), None, _TOO_LARGE, True),
        TooLargeTestCase("the right number", (_NINES,), None, "1" + "0" * 29, True),
        TooLargeTestCase("cut off", (_NINES,), None, "9" * 28 + "0", False),
        TooLargeTestCase("one that fits", ("9" * 28 + "4",), None, "9" * 28 + "0", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_rounding_when_compared_then_only_one_too_large_excuses_it(
    test_case: TooLargeTestCase,
) -> None:
    pair: tuple[Answer, Answer] = (test_case.own, test_case.theirs)
    found: bool = is_null_when_large(requirement=_ROUND, row=test_case.row, pair=pair)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        TooLargeTestCase(
            "39 digits it holds", ("1" + "0" * 36, "0.01"), "1" + "0" * 38, None, True
        ),
        TooLargeTestCase("NULL for those", ("1" + "0" * 36, "0.01"), None, None, False),
        TooLargeTestCase("39 digits too large", ("6" + "0" * 36, "0.01"), None, None, True),
        TooLargeTestCase(
            "a number for those", ("6" + "0" * 36, "0.01"), "6" + "0" * 38, None, False
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_bignumeric_divide_when_checked_then_only_what_it_cannot_hold_is_null(
    test_case: TooLargeTestCase,
) -> None:
    found: bool = is_true_to_tree(requirement=_LONG_DIVIDE, row=test_case.row, own=test_case.own)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "a 39-digit answer fits ClickHouse's 256 bits",
            _LONG_ROUND,
            (_LONG,),
            _LONGER,
            _TOO_LARGE,
            _LARGE,
            "wrong",
            "clickhouse",
        ),
        FloatRowTestCase(
            "below zero too",
            _LONG_ROUND,
            ("-" + _LONG,),
            "-" + _LONGER,
            _TOO_LARGE,
            _LARGE,
            "wrong",
            "clickhouse",
        ),
        FloatRowTestCase(
            "the number itself",
            _LONG_ROUND,
            (_LONG,),
            _LONGER,
            _LONGER,
            _LARGE,
            _ALLOWED,
            "clickhouse",
        ),
        FloatRowTestCase(
            "PostgreSQL stops at 76 digits",
            _LONG_ROUND,
            (_LONG,),
            _LONGER,
            _TOO_LARGE,
            _LARGE,
            _DIFFER,
            "postgres",
        ),
        FloatRowTestCase(
            "a 39-digit quotient fits ClickHouse too",
            _LONG_DIVIDE,
            ("1" + "0" * 36, "0.01"),
            _LONGER,
            _TOO_LARGE,
            _LARGE,
            "wrong",
            "clickhouse",
        ),
        FloatRowTestCase(
            "a whole sum is written in 128 bits, which are full",
            _SUM,
            (_LONG, _LONG),
            "1" + "9" * 37 + "8",
            _TOO_LARGE,
            _LARGE,
            _DIFFER,
            "clickhouse",
        ),
        FloatRowTestCase(
            "and hold a smaller one",
            _SUM,
            (_LONG, "1"),
            _LONGER,
            _TOO_LARGE,
            _LARGE,
            "wrong",
            "clickhouse",
        ),
        FloatRowTestCase(
            "a product with decimals is written in 256",
            _PRODUCT,
            (_LONG, "1.50"),
            "1" + "4" + "9" * 36 + "8.5",
            _TOO_LARGE,
            _LARGE,
            "wrong",
            "clickhouse",
        ),
        FloatRowTestCase(
            "the lowest number of 128 bits has no opposite there",
            _MINUS,
            ("-" + _LONG, _REST),
            str(2**127),
            _TOO_LARGE,
            _LARGE,
            _DIFFER,
            "clickhouse",
        ),
        FloatRowTestCase(
            "the next one has",
            _MINUS,
            ("-" + _LONG, str(int(_REST) - 1)),
            str(2**127 - 1),
            _TOO_LARGE,
            _LARGE,
            "wrong",
            "clickhouse",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_number_of_39_digits_when_a_target_fails_then_only_a_type_that_is_full_excuses_it(
    test_case: FloatRowTestCase,
) -> None:
    column: dict[str, list[int]] = {"decimal": [38, 0]}
    assert direction_of(test_case=test_case, column=column) == test_case.expected_outcome
