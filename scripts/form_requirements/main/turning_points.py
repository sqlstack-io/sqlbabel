"""The values beside a constant whose answers are around either end of floating point."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements._helpers.floats import largest_float, nearest_float
from scripts.form_requirements.constants import DIGITS_OF, MULTIPLY, SMALLEST_POWER
from scripts.form_requirements.models import FloatType


def turning_points(*, operator: str, constant: Fraction, kind: FloatType) -> tuple[str, ...]:
    """The values whose product with, or quotient by, `constant` is around either end."""
    step: Fraction = Fraction(1, 2 ** (DIGITS_OF[kind.bits] - 1))
    found: list[str] = []
    for end in (Fraction(largest_float(kind)), Fraction(2) ** (SMALLEST_POWER[kind.bits] - 1)):
        there: Fraction = end / constant if operator == MULTIPLY else end * constant
        for near in (there * (1 - step), there, there * (1 + step)):
            number: float = nearest_float(value=near, kind=kind)
            if number and math.isfinite(number):
                found.append(repr(number))
    return tuple(found)
