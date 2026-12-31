"""One number cut to a number of decimals, or to its sign."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import DOWN, HALF_TO_EVEN, TOWARD_ZERO, UP


def signed_rounded(*, value: Fraction, decimals: int, rounding: str) -> Fraction:
    """`value`, on either side of zero, to `decimals` decimals, or to tens and up below none."""
    if rounding in (DOWN, UP):
        unit: Fraction = Fraction(10) ** -decimals
        return (value // unit if rounding == DOWN else -(-value // unit)) * unit
    size: Fraction = rounded(value=abs(value), decimals=decimals, rounding=rounding)
    return size if value >= 0 else -size


def rounded_float(*, value: float, rounding: str, keeps_sign: bool) -> float:
    """The exact whole number, which every width holds. A zero has the value's sign, or none."""
    if not math.isfinite(value):
        return value
    size: float = abs(float(signed_rounded(value=Fraction(value), decimals=0, rounding=rounding)))
    if size == 0 and not keeps_sign:
        return 0.0
    return math.copysign(size, value)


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


def sign_of(number: Fraction | float) -> int:
    """-1, 0 or 1. Not for NaN, which each warehouse answers in its own way."""
    return (number > 0) - (number < 0)
