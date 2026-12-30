"""The pairs every exact divide must be tested on."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.rounding import rounding_pairs
from scripts.form_requirements.constants import SIGNS
from scripts.form_requirements.main.decimal_extremes import decimal_extremes
from scripts.form_requirements.models import DecimalType, DivideCase


def divide_cases(
    *, dividend: DecimalType, divisor: DecimalType, decimals: int
) -> tuple[DivideCase, ...]:
    """Every extreme divided by every extreme, then each rounding pair with every sign."""
    cases: list[DivideCase] = []
    for left in decimal_extremes(dividend):
        cases += [
            DivideCase(f"{left.name} / {right.name}", left.value, right.value)
            for right in decimal_extremes(divisor)
        ]
    for pair in rounding_pairs(dividend=dividend, divisor=divisor, decimals=decimals):
        cases += [
            DivideCase(
                f"{pair.name}, {signs}",
                decimal_text(steps=pair.dividend * left_sign, kind=dividend),
                decimal_text(steps=pair.divisor * right_sign, kind=divisor),
            )
            for signs, left_sign, right_sign in SIGNS
        ]
    return tuple(cases)
