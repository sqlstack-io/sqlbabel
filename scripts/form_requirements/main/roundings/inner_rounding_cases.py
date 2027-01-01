"""The pairs on which rounding a divide before using its answer changes the next one."""

from __future__ import annotations

from fractions import Fraction
from itertools import product

from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements._helpers.rounded import rounded
from scripts.form_requirements.constants import INNER_ROUNDING_PAIRS, INNER_ROUNDING_STEPS, SIGNS
from scripts.form_requirements.models import DivideCase, NestedDivide


def inner_rounding_cases(nested: NestedDivide) -> tuple[DivideCase, ...]:
    """The first few pairs, with every sign. None of them divides by an answer rounded to zero."""
    cases: list[DivideCase] = []
    for left, right in product(range(1, INNER_ROUNDING_STEPS + 1), repeat=2):
        if len(cases) == INNER_ROUNDING_PAIRS * len(SIGNS):
            break
        if left <= largest_steps(nested.dividend) and right <= largest_steps(nested.divisor):
            cases += _cases(nested=nested, left=left, right=right)
    return tuple(cases)


def _cases(*, nested: NestedDivide, left: int, right: int) -> list[DivideCase]:
    dividend: Fraction = Fraction(left, 10**nested.dividend.scale)
    divisor: Fraction = Fraction(right, 10**nested.divisor.scale)
    other: Fraction = dividend if nested.other_is_dividend else divisor
    exact: Fraction = dividend / divisor
    kept: Fraction = rounded(value=exact, decimals=nested.inner_decimals, rounding=nested.rounding)
    if not kept:
        return []
    answers: set[Fraction] = {
        rounded(
            value=inner / other if nested.inner_is_dividend else other / inner,
            decimals=nested.decimals,
            rounding=nested.rounding,
        )
        for inner in (exact, kept)
    }
    if len(answers) == 1:
        return []
    return [
        DivideCase(
            f"{left} over {right} rounded before its next divide, {signs}",
            decimal_text(steps=left * left_sign, kind=nested.dividend),
            decimal_text(steps=right * right_sign, kind=nested.divisor),
        )
        for signs, left_sign, right_sign in SIGNS
    ]
