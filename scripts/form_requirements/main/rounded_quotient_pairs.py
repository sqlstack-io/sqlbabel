"""Divides whose answer is rounded a second time, where doing both at once shows."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements._helpers.decimals import largest_steps
from scripts.form_requirements.models import DecimalType


def rounded_quotient_pairs(
    *, dividend: DecimalType, divisor: DecimalType, inner_decimals: int, digits: int
) -> tuple[tuple[int, int], ...]:
    """Answers beside a point that the first rounding moves them onto, where the types hold any."""
    unit: Fraction = Fraction(10) ** -digits
    found: list[tuple[int, int]] = []
    smallest: Fraction = 2 * Fraction(10) ** (inner_decimals - dividend.scale)
    for size in range(divisor.precision - divisor.scale):
        value: int = 2 * 10**size
        steps: int = value * 10**divisor.scale
        if value <= smallest or steps > largest_steps(divisor):
            continue
        for point in (unit / 2, unit, 3 * unit / 2, 2 * unit):
            exact: Fraction = point * value * 10**dividend.scale
            if exact.denominator != 1:
                continue
            for beside in (exact.numerator - 1, exact.numerator, exact.numerator + 1):
                if beside <= largest_steps(dividend):
                    found += [(beside, steps), (-beside, steps)]
        if found:
            break
    return tuple(found)
