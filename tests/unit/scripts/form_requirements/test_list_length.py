"""The length of a list worked out by hand, and how far a warehouse's answer may be from it."""

from __future__ import annotations

import math

import pytest

from scripts.form_requirements.main.floats.list_length import list_length
from scripts.form_requirements.main.floats.list_steps import list_steps
from scripts.form_requirements.models import FloatResult
from tests.unit.scripts.form_requirements._test_types import ListLengthTestCase, ListStepsTestCase

_SIZES: str = "sum of the sizes"
_ROOT: str = "root of the sum of the squares"
_SQUARES: str = "sum of the squares"
_LARGEST: str = "largest size"


@pytest.mark.parametrize(
    "test_case",
    (
        ListLengthTestCase("sizes lose their sign", _SIZES, [3.0, -4.0], "7.0", False),
        ListLengthTestCase("a root", _ROOT, [3.0, -4.0], "5.0", False),
        ListLengthTestCase("the largest", _LARGEST, [3.0, -4.0], "4.0", False),
        ListLengthTestCase("an empty list", _ROOT, [], "0.0", False),
        ListLengthTestCase(
            "small numbers that count together",
            _SIZES,
            [1e16, 1.0, 1.0],
            "1.0000000000000002e+16",
            False,
        ),
        ListLengthTestCase(
            "a small square is rounded first",
            _ROOT,
            [1.6e-162, 1.6e-162],
            "3.1434555694052576e-162",
            False,
        ),
        ListLengthTestCase("a square too small beside 1", _ROOT, [1.0, 1e-200], "1.0", False),
        ListLengthTestCase("a square that is infinity", _ROOT, [1e200, 1.0], "inf", False),
        ListLengthTestCase("squares too large together", _ROOT, [1.3e154] * 3, "inf", True),
        ListLengthTestCase("a sum too large", _SIZES, [1.7e308, -1.7e308], "inf", True),
        ListLengthTestCase(
            "rounded additions stay finite before a square that is infinity",
            _ROOT,
            [1.3407807929942596e154, 9e145, 9e145, 9e145, 9e145, 1e200],
            "inf",
            False,
        ),
        ListLengthTestCase(
            "the same additions from the last are too large",
            _ROOT,
            [9e145, 9e145, 9e145, 9e145, 1.3407807929942596e154, 1e200],
            "inf",
            True,
        ),
        ListLengthTestCase(
            "a sum after a square that is infinity",
            _ROOT,
            [1e200, 1.3e154, 1.3e154, 1.3e154],
            "inf",
            False,
        ),
        ListLengthTestCase("squares without a root", _SQUARES, [3.0, -4.0], "25.0", False),
        ListLengthTestCase(
            "squares too small alone count beside a larger one",
            _SQUARES,
            [2.0**-511, *[2.0**-538] * 16],
            "2.2250738585072034e-308",
            False,
        ),
        ListLengthTestCase(
            "squares that all round to 0 stay 0", _SQUARES, [2.0**-538] * 4, "0.0", False
        ),
        ListLengthTestCase("one square too large", _SQUARES, [1e200], "inf", False),
        ListLengthTestCase("infinity is not too large", _ROOT, [1e200, -math.inf], "inf", False),
        ListLengthTestCase("NaN wins over one too large", _ROOT, [1e200, math.nan], "nan", False),
        ListLengthTestCase("the largest skips NaN", _LARGEST, [math.nan, -2.0], "2.0", False),
        ListLengthTestCase("only NaN has no largest", _LARGEST, [math.nan], "0.0", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_list_when_its_length_is_worked_out_then_only_squares_are_rounded_first(
    test_case: ListLengthTestCase,
) -> None:
    found: FloatResult = list_length(of=test_case.of, numbers=test_case.numbers)
    assert (repr(found.number), found.past) == (test_case.expected_number, test_case.expected_past)


@pytest.mark.parametrize(
    "test_case",
    (
        ListStepsTestCase("one number is exact", _SIZES, [1.0], 0),
        ListStepsTestCase("two sizes", _SIZES, [1.0] * 2, 3),
        ListStepsTestCase("1,001 sizes", _SIZES, [1.0] * 1001, 1002),
        ListStepsTestCase("1,001 squares", _ROOT, [1.0] * 1001, 503),
        ListStepsTestCase("one square is exact", _SQUARES, [1e-162], 0),
        ListStepsTestCase("two squares", _SQUARES, [1.0, 2.0], 4),
        ListStepsTestCase("three squares below the normal numbers", _SQUARES, [1e-160] * 3, 7),
        ListStepsTestCase("squares of zero are exact", _SQUARES, [1.0, 0.0, 0.0], 5),
        ListStepsTestCase("the largest is exact", _LARGEST, [1.0] * 1001, 0),
    ),
    ids=lambda case: case.description,
)
def test_given_more_numbers_when_added_then_the_answer_may_be_further_off(
    test_case: ListStepsTestCase,
) -> None:
    assert list_steps(of=test_case.of, numbers=test_case.numbers) == test_case.expected_steps
