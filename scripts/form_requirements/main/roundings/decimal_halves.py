"""The floating-point numbers a rounding to decimals must be tested on."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements._helpers.floats import both_beside, float_of, nearest_float
from scripts.form_requirements.constants import (
    DIGITS_BESIDE_HALVES,
    DIGITS_OF,
    EVEN_HALVES,
    HALF_TO_EVEN,
    HALVES_ALWAYS,
    HALVES_EACH,
    SPREAD,
)
from scripts.form_requirements.models import FloatType


def decimal_halves(*, decimals: int, kind: FloatType, rounding: str) -> tuple[str, ...]:
    """Both signs of written halves of up to 17 digits, those beside them, and exact halves."""
    last: int = 2 ** (DIGITS_OF[kind.bits] - 1)
    below, largest, _ = both_beside(number=float(last), kind=kind)
    small: float = float_of(text=repr(float(10) ** -(decimals + 2)), kind=kind)
    first: float = nearest_float(value=Fraction(5, 10 ** (decimals + 1)), kind=kind)
    found: list[float] = [largest, below, small, *both_beside(number=first, kind=kind)]
    for digits in DIGITS_BESIDE_HALVES:
        most: int = 10 ** max(digits - 1, 1)
        for number in range(1, HALVES_EACH + 1):
            kept: int = most // 10 + number * SPREAD**3 % (most - most // 10)
            written: Fraction = Fraction(10 * kept + 5, 10 ** (decimals + 1))
            nearest: float = nearest_float(value=written, kind=kind)
            found += both_beside(number=nearest, kind=kind)
    for steps in HALVES_ALWAYS[kind.bits] + EVEN_HALVES * (rounding == HALF_TO_EVEN):
        always: Fraction = Fraction(steps, 10 ** (decimals + 1))
        found += both_beside(number=nearest_float(value=always, kind=kind), kind=kind)
    parts: int = 2 ** (decimals + 1)
    for number in range(1, HALVES_EACH + 1):
        odd: int = 2 * (number * SPREAD**3 % (last // parts)) + 1
        found += [odd / parts, (2 * number + 1) / parts]
    signed: list[str] = []
    for one in found:
        signed += [repr(one), repr(-one)]
    return tuple(dict.fromkeys(signed))
