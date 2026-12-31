"""The numbers a rounding must be tested on, and how each rounding answers them."""

from __future__ import annotations

from fractions import Fraction

import pytest

from scripts.form_requirements._helpers.rounded import signed_rounded
from scripts.form_requirements.main.roundings.rounded_quotient_pairs import rounded_quotient_pairs
from scripts.form_requirements.main.roundings.rounding_steps import rounding_steps
from scripts.form_requirements.main.wholes.whole_rounding import whole_rounding
from scripts.form_requirements.models import DecimalType, WholeType
from tests.unit.scripts.form_requirements._test_types import (
    RoundedQuotientTestCase,
    RoundingStepsTestCase,
    SignedRoundingTestCase,
    WholeRoundingTestCase,
)

_TIES: tuple[int, ...] = (-250, -150, 150, 250)


@pytest.mark.parametrize(
    "test_case",
    (
        RoundingStepsTestCase(
            "two decimals cut: ties after an even and an odd digit, and the largest number",
            DecimalType(5, 2),
            0,
            {49, 50, 51, 149, 150, 151, -50, -150, 99, 100, 101, 99_949, 99_950, 99_999},
        ),
        RoundingStepsTestCase("nothing cut", DecimalType(5, 2), 2, set()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_rounding_when_steps_are_made_then_each_point_has_both_sides(
    test_case: RoundingStepsTestCase,
) -> None:
    steps: tuple[int, ...] = rounding_steps(kind=test_case.kind, digits=test_case.digits)
    assert test_case.expected_steps <= set(steps)
    assert bool(steps) == bool(test_case.expected_steps)


@pytest.mark.parametrize(
    "test_case",
    (
        WholeRoundingTestCase(
            "both ends of a signed type, whose last ties are not at the same place",
            WholeType(8, signed=True),
            -1,
            {4, 5, 6, 14, 15, 16, -15, 120, 124, 125, 126, -124, -125, -126, -120},
        ),
        WholeRoundingTestCase(
            "an unsigned type whose largest number is a tie",
            WholeType(8, signed=False),
            -1,
            {5, 15, 244, 245, 246, 250, 254, 255},
        ),
        WholeRoundingTestCase("nothing cut", WholeType(8, signed=True), 0, set()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_whole_type_when_rounding_is_tested_then_both_ends_and_every_tie_are_there(
    test_case: WholeRoundingTestCase,
) -> None:
    numbers: tuple[int, ...] = whole_rounding(kind=test_case.kind, digits=test_case.digits)
    assert test_case.expected_numbers <= set(numbers)
    assert bool(numbers) == bool(test_case.expected_numbers)


@pytest.mark.parametrize(
    "test_case",
    (
        SignedRoundingTestCase(
            "halves away from zero", "half away from zero", (-300, -200, 200, 300)
        ),
        SignedRoundingTestCase("halves to even", "half to even", (-200, -200, 200, 200)),
        SignedRoundingTestCase("toward zero", "toward zero", (-200, -100, 100, 200)),
        SignedRoundingTestCase("down", "down", (-300, -200, 100, 200)),
        SignedRoundingTestCase("up", "up", (-200, -100, 200, 300)),
    ),
    ids=lambda case: case.description,
)
def test_given_ties_at_hundreds_when_rounded_then_the_sign_and_the_digit_decide(
    test_case: SignedRoundingTestCase,
) -> None:
    answers: tuple[Fraction, ...] = tuple(
        signed_rounded(value=Fraction(tie), decimals=-2, rounding=test_case.rounding)
        for tie in _TIES
    )
    assert answers == test_case.expected_answers


@pytest.mark.parametrize(
    "test_case",
    (
        RoundedQuotientTestCase(
            "999.99 / 200000 is 0.00499995: 0.00 at once, but 0.01 through 0.005000",
            DecimalType(18, 2),
            {(99_999, 20_000_000), (100_000, 20_000_000), (-99_999, 20_000_000)},
        ),
        RoundedQuotientTestCase("types too small for any such pair", DecimalType(5, 2), set()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_divide_rounded_twice_when_pairs_are_made_then_the_moved_ones_are_there(
    test_case: RoundedQuotientTestCase,
) -> None:
    pairs: tuple[tuple[int, int], ...] = rounded_quotient_pairs(
        dividend=test_case.kind, divisor=test_case.kind, inner_decimals=6, digits=2
    )
    assert test_case.expected_pairs <= set(pairs)
    assert bool(pairs) == bool(test_case.expected_pairs)
