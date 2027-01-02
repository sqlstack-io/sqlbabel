"""The floating-point numbers a cut to decimals must be tested on."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements._helpers.floats import both_beside, nearest_float
from scripts.form_requirements.constants import (
    CUTS_ALWAYS,
    DIGITS_BESIDE_HALVES,
    DIGITS_OF,
    HALVES_EACH,
    SPREAD,
)
from scripts.form_requirements.models import FloatType


def decimal_cuts(*, decimals: int, kind: FloatType) -> tuple[str, ...]:
    """Both signs of written decimals of up to 17 digits, and those beside them."""
    steps: list[int] = [1, 2 ** (DIGITS_OF[kind.bits] - 1) * 10**decimals]
    for digits in DIGITS_BESIDE_HALVES:
        most: int = 10**digits
        steps += [
            most // 10 + number * SPREAD**3 % (most - most // 10)
            for number in range(1, HALVES_EACH + 1)
        ]
    found: list[float] = [float(text) for text in CUTS_ALWAYS]
    for step in steps:
        written: Fraction = Fraction(step, 10**decimals)
        found += both_beside(number=nearest_float(value=written, kind=kind), kind=kind)
    signed: list[str] = []
    for one in found:
        signed += [repr(one), repr(-one)]
    return tuple(dict.fromkeys(signed))
