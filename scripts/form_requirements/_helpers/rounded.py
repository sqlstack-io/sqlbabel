"""One exact number cut to a number of decimals."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements.constants import DOWN, HALF_TO_EVEN, TOWARD_ZERO, UP


def signed_rounded(*, value: Fraction, decimals: int, rounding: str) -> Fraction:
    """`value`, on either side of zero, to `decimals` decimals, or to tens and up below none."""
    if rounding in (DOWN, UP):
        unit: Fraction = Fraction(10) ** -decimals
        return (value // unit if rounding == DOWN else -(-value // unit)) * unit
    size: Fraction = rounded(value=abs(value), decimals=decimals, rounding=rounding)
    return size if value >= 0 else -size


def rounded(*, value: Fraction, decimals: int, rounding: str) -> Fraction:
    """`value`, which is above zero, to `decimals` decimals."""
    unit: Fraction = Fraction(10) ** -decimals
    steps: Fraction = value / unit
    whole: int = steps.numerator // steps.denominator
    past: Fraction = steps - whole
    half: Fraction = Fraction(1, 2)
    if rounding == TOWARD_ZERO:
        up: bool = False
    elif rounding == HALF_TO_EVEN and past == half:
        up = whole % 2 == 1
    else:
        up = past >= half
    return (whole + up) * unit
