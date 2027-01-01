"""Numbers whose product with a constant, or quotient by it, is rounded to a whole one."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements._helpers.floats import (
    float_of,
    largest_float,
    nearest_float,
    smallest_float,
)
from scripts.form_requirements.constants import (
    DECIMALS_TESTED,
    DIGITS_OF,
    MULTIPLY,
    PRODUCTS_TESTED,
    SMALL_STEPS_TESTED,
)
from scripts.form_requirements.models import FloatType


def rounded_products(*, operator: str, constant: Fraction, kind: FloatType) -> tuple[str, ...]:
    """Both signs of the numbers nearest a whole answer, a half or either end, and beside them."""
    scale: Fraction = constant if operator == MULTIPLY else 1 / constant
    last: int = 2 ** (DIGITS_OF[kind.bits] - 1)
    found: list[float] = [float_of(text=text, kind=kind) for text in DECIMALS_TESTED]
    found += [smallest_float(kind) * steps for steps in SMALL_STEPS_TESTED]
    answers: list[Fraction] = [Fraction(largest_float(kind))]
    for whole in (*PRODUCTS_TESTED, last - 1, last):
        answers += [Fraction(whole), whole + Fraction(1, 2)]
    for answer in answers:
        nearest: float = nearest_float(value=answer / scale, kind=kind)
        if math.isfinite(nearest):
            found += [math.nextafter(nearest, 0), nearest, math.nextafter(nearest, math.inf)]
    signed: list[str] = []
    for number in found:
        signed += [repr(number), repr(-number)]
    return tuple(dict.fromkeys(signed))
