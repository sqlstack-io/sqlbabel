"""The floating-point numbers a rounding to decimals must be tested on."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import (
    DIGITS_BESIDE_HALVES,
    DIGITS_OF,
    HALVES_EACH,
    SPREAD,
)
from scripts.form_requirements.models import FloatType


def decimal_halves(*, decimals: int, kind: FloatType) -> tuple[str, ...]:
    """Both signs of written halves of up to 17 digits, those beside them, and exact halves."""
    last: int = 2 ** (DIGITS_OF[kind.bits] - 1)
    found: list[float] = [float(last), math.nextafter(last, 0), float(10) ** -(decimals + 2)]
    first: float = float(Fraction(5, 10 ** (decimals + 1)))
    found += [math.nextafter(first, 0), first, math.nextafter(first, math.inf)]
    for digits in DIGITS_BESIDE_HALVES:
        most: int = 10 ** max(digits - 1, 1)
        for number in range(1, HALVES_EACH + 1):
            kept: int = most // 10 + number * SPREAD**3 % (most - most // 10)
            written: Fraction = Fraction(10 * kept + 5, 10 ** (decimals + 1))
            nearest: float = float(written)
            found += [math.nextafter(nearest, 0), nearest, math.nextafter(nearest, math.inf)]
    steps: int = 2 ** (decimals + 1)
    for number in range(1, HALVES_EACH + 1):
        odd: int = 2 * (number * SPREAD**3 % (last // steps)) + 1
        found += [odd / steps, (2 * number + 1) / steps]
    signed: list[str] = []
    for one in found:
        signed += [repr(one), repr(-one)]
    return tuple(dict.fromkeys(signed))
