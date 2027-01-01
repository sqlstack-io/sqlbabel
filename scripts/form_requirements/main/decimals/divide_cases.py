"""The pairs every exact divide must be tested on."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.largest import largest_answers
from scripts.form_requirements._helpers.rounding import by_value_rounding_pairs, rounding_pairs
from scripts.form_requirements.constants import SIGNS
from scripts.form_requirements.main.decimals.decimal_extremes import decimal_extremes
from scripts.form_requirements.models import DecimalType, DivideCase, RoundingPair


def divide_cases(
    *, dividend: DecimalType, divisor: DecimalType, result: DecimalType | None
) -> tuple[DivideCase, ...]:
    """Extremes, rounding pairs and largest answers. `None` when the values decide the decimals."""
    cases: list[DivideCase] = []
    for left in decimal_extremes(dividend):
        cases += [
            DivideCase(f"{left.name} / {right.name}", left.value, right.value)
            for right in decimal_extremes(divisor)
        ]
    pairs: tuple[RoundingPair, ...] = (
        by_value_rounding_pairs(dividend=dividend, divisor=divisor)
        if result is None
        else (
            *rounding_pairs(dividend=dividend, divisor=divisor, decimals=result.scale),
            *largest_answers(dividend=dividend, divisor=divisor, result=result),
        )
    )
    for pair in pairs:
        cases += [
            DivideCase(
                f"{pair.name}, {signs}",
                decimal_text(steps=pair.dividend * left_sign, kind=dividend),
                decimal_text(steps=pair.divisor * right_sign, kind=divisor),
            )
            for signs, left_sign, right_sign in SIGNS
        ]
    return tuple(cases)
