"""The product of a list worked out by hand, one multiply at a time."""

from __future__ import annotations

import math

import pytest

from scripts.form_requirements.main.floats.list_product import list_product
from scripts.form_requirements.models import FloatResult
from tests.unit.scripts.form_requirements._test_types import ListProductTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        ListProductTestCase("whole numbers", [2.0, -3.0, 4.0], "-24.0", False),
        ListProductTestCase("first to last", [0.1, 0.7, 1.1, 1.3], "0.10010000000000001", False),
        ListProductTestCase("last to first", [1.3, 1.1, 0.7, 0.1], "0.10010000000000002", False),
        ListProductTestCase("too large on the way", [1e200, 1e200, 1e-200], "inf", True),
        ListProductTestCase("the same numbers that fit", [1e200, 1e-200, 1e200], "1e+200", False),
        ListProductTestCase("too small on the way", [1e-200, 1e-200, 1e200], "0.0", True),
        ListProductTestCase("too large before a zero", [1e200, 1e200, 0.0], "nan", True),
        ListProductTestCase("a zero first", [0.0, 1e200, 1e200], "0.0", False),
        ListProductTestCase("too small before NaN", [1e-200, 1e-200, math.nan], "nan", True),
        ListProductTestCase("infinity first", [math.inf, 1e200, 1e200], "inf", False),
        ListProductTestCase("a zero keeps its sign", [0.0, -5.0], "-0.0", False),
        ListProductTestCase("a number that is still not zero", [5e-324, 0.75], "5e-324", False),
        ListProductTestCase("half of the smallest number", [5e-324, 0.5], "0.0", True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_list_when_multiplied_then_each_step_is_rounded_in_order(
    test_case: ListProductTestCase,
) -> None:
    found: FloatResult = list_product(test_case.numbers)
    assert (repr(found.number), found.past) == (test_case.expected_number, test_case.expected_past)
