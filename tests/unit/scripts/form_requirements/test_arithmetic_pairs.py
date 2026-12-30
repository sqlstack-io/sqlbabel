"""The pairs an add, a subtract and a multiply must be tested on, in steps of last decimals."""

from __future__ import annotations

import pytest

from scripts.form_requirements.main.product_pairs import product_pairs
from scripts.form_requirements.main.sum_pairs import sum_pairs
from scripts.form_requirements.models import DecimalType
from tests.unit.scripts.form_requirements._test_types import StepPairsTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        StepPairsTestCase(
            "13 decimals rounded to 12: 5 of the last ones are a half",
            DecimalType(18, 7),
            DecimalType(18, 6),
            DecimalType(35, 12),
            {(4, 1), (5, 1), (6, 1), (-5, 1), (15, 1)},
        ),
        StepPairsTestCase(
            "the largest answer 38 digits hold, and one past it",
            DecimalType(38, 0),
            DecimalType(38, 0),
            DecimalType(38, 0),
            {(10**38 // 7, 7), (10**38 // 7 + 1, 7), (2**127 // 7, 7), (2**127 // 7 + 1, -7)},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_multiply_when_pairs_are_made_then_both_sides_of_each_limit_are_there(
    test_case: StepPairsTestCase,
) -> None:
    pairs: tuple[tuple[int, int], ...] = product_pairs(
        left=test_case.left, right=test_case.right, result=test_case.result
    )
    assert test_case.expected_pairs <= set(pairs)


@pytest.mark.parametrize(
    "test_case",
    (
        StepPairsTestCase(
            "one decimal rounded off",
            DecimalType(38, 10),
            DecimalType(38, 10),
            DecimalType(38, 9),
            {(5, 0), (4, 1), (6, -1), (-5, 0)},
        ),
        StepPairsTestCase(
            "a side past the answer's type, and another that brings it back",
            DecimalType(38, 0),
            DecimalType(38, 10),
            DecimalType(38, 10),
            {(10**28, 0), (10**28, -(10**38 - 1)), (10**28 - 1, 7)},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_sum_when_pairs_are_made_then_both_sides_of_each_limit_are_there(
    test_case: StepPairsTestCase,
) -> None:
    pairs: tuple[tuple[int, int], ...] = sum_pairs(
        left=test_case.left, right=test_case.right, result=test_case.result
    )
    assert test_case.expected_pairs <= set(pairs)
