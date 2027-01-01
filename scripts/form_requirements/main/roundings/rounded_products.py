"""Numbers whose product with a constant is rounded to a whole one."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import DIGITS_OF, PRODUCTS_TESTED
from scripts.form_requirements.models import FloatType


def rounded_products(*, constant: Fraction, kind: FloatType) -> tuple[str, ...]:
    """Both signs of the numbers nearest a product of a whole number or a half, and beside them."""
    last: int = 2 ** (DIGITS_OF[kind.bits] - 1)
    found: list[float] = []
    for whole in (*PRODUCTS_TESTED, last - 1, last):
        for product in (Fraction(whole), whole + Fraction(1, 2)):
            nearest: float = float(product / constant)
            found += [math.nextafter(nearest, 0), nearest, math.nextafter(nearest, math.inf)]
    signed: list[str] = []
    for number in found:
        signed += [repr(number), repr(-number)]
    return tuple(dict.fromkeys(signed))
