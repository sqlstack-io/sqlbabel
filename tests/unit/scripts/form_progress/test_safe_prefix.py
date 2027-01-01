"""When NULL may stand for a whole divide or a rounding too large for its type."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.null_when_large import is_null_when_large
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import TooLargeTestCase

_ENTRY: str = '\n[[requirement]]\nwarehouse = "bigquery"\nfeatures = ["f"]\n'
_DIVIDE, _LONG_DIVIDE, _ROUND = parse_requirements(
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
    "types = [{ a = [38, 9], result = [38, 9] }]\n"
)
_LOWEST: str = "-9223372036854775808"
_PAST: str = "9223372036854775808"
_NINES: str = "9" * 29
_TOO_LARGE: Answer = {"error": "out of range"}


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
