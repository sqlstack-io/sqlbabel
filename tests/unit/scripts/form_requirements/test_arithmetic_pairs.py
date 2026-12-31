"""The pairs an add, a subtract and a multiply must be tested on, in steps of last decimals."""

from __future__ import annotations

import pytest

from scripts.form_requirements.main.decimals.product_pairs import product_pairs
from scripts.form_requirements.main.decimals.storage_edges import storage_edges
from scripts.form_requirements.main.decimals.sum_pairs import sum_pairs
from scripts.form_requirements.models import DecimalType
from tests.unit.scripts.form_requirements._test_types import StepPairsTestCase, StorageEdgesTestCase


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


@pytest.mark.parametrize(
    "test_case",
    (
        StorageEdgesTestCase(
            "a product in 32 bits, and the one beside it",
            "multiply",
            DecimalType(9, 0),
            DecimalType(9, 0),
            DecimalType(9, 0),
            {(32768, -65536), (32768, -65535)},
        ),
        StorageEdgesTestCase(
            "a product whose last decimal is rounded off",
            "multiply",
            DecimalType(9, 1),
            DecimalType(9, 0),
            DecimalType(9, 0),
            {(327680, -65536)},
        ),
        StorageEdgesTestCase(
            "a sum in 128 bits, and the one beside it",
            "add",
            DecimalType(38, 0),
            DecimalType(38, 0),
            DecimalType(38, 0),
            {(-(2**127 - 10**38 + 1), -(10**38 - 1)), (-(2**127 - 10**38), -(10**38 - 1))},
        ),
        StorageEdgesTestCase(
            "a sum of sides with different decimals",
            "subtract",
            DecimalType(12, 0),
            DecimalType(9, 2),
            DecimalType(14, 2),
            {(-(2**31 // 100), 2**31 % 100)},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_calculation_behind_a_minus_when_pairs_are_made_then_it_reaches_the_storages_end(
    test_case: StorageEdgesTestCase,
) -> None:
    pairs: tuple[tuple[int, int], ...] = storage_edges(
        operator=test_case.operator,
        left=test_case.left,
        right=test_case.right,
        result=test_case.result,
    )
    assert test_case.expected_pairs <= set(pairs)


@pytest.mark.parametrize(
    "test_case",
    (
        StorageEdgesTestCase(
            "two numbers of nine digits",
            "add",
            DecimalType(9, 0),
            DecimalType(9, 0),
            DecimalType(9, 0),
            set(),
        ),
        StorageEdgesTestCase(
            "two numbers of eighteen digits reach only the smaller storage's",
            "subtract",
            DecimalType(18, 0),
            DecimalType(18, 0),
            DecimalType(18, 0),
            {(0, 2**31), (0, 2**31 - 1)},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_sum_too_small_for_a_storage_when_pairs_are_made_then_there_are_none_for_it(
    test_case: StorageEdgesTestCase,
) -> None:
    pairs: tuple[tuple[int, int], ...] = storage_edges(
        operator=test_case.operator,
        left=test_case.left,
        right=test_case.right,
        result=test_case.result,
    )
    assert {(abs(one), abs(other)) for one, other in pairs} == test_case.expected_pairs
