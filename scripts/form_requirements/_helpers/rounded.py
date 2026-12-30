"""One exact number cut to a number of decimals."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements.constants import HALF_TO_EVEN, TOWARD_ZERO


def rounded(*, value: Fraction, decimals: int, rounding: str) -> Fraction:
    """`value`, which is above zero, to `decimals` decimals."""
    steps: Fraction = value * 10**decimals
    whole: int = steps.numerator // steps.denominator
    past: Fraction = steps - whole
    half: Fraction = Fraction(1, 2)
    if rounding == TOWARD_ZERO:
        up: bool = False
    elif rounding == HALF_TO_EVEN and past == half:
        up = whole % 2 == 1
    else:
        up = past >= half
    return Fraction(whole + up, 10**decimals)
