"""A floating-point number rounded to decimals as one warehouse's own function does it."""

from __future__ import annotations

import math
import sys
from fractions import Fraction

from scripts.form_requirements._helpers.rounded import rounded
from scripts.form_requirements.constants import (
    EXACT_NUMBER,
    HALF_AWAY_FROM_ZERO,
    NEAREST_PRODUCT,
    SHORTEST_TEXT,
)


def rounded_decimals(*, value: float, decimals: int, rule: str) -> float:
    """Halves go away from zero. A zero keeps the value's sign."""
    if not math.isfinite(value):
        return value
    size: float = abs(value)
    if rule in (EXACT_NUMBER, SHORTEST_TEXT):
        exact: Fraction = Fraction(size) if rule == EXACT_NUMBER else Fraction(repr(size))
        cut: Fraction = rounded(value=exact, decimals=decimals, rounding=HALF_AWAY_FROM_ZERO)
        return math.copysign(float(cut), value)
    looks: bool = rule != NEAREST_PRODUCT
    if not looks and size >= 2 ** (sys.float_info.mant_dig - 1):
        return value
    return math.copysign(_from_product(size=size, decimals=decimals, looks=looks), value)


def _from_product(*, size: float, decimals: int, looks: bool) -> float:
    """A half that the exact product is below goes toward zero, when the warehouse looks at that."""
    power: float = float(10**decimals)
    product: float = size * power
    if math.isinf(product):
        return size
    below, whole = math.modf(product)
    is_half: bool = below == float(Fraction(1, 2))
    goes_up: bool = below >= float(Fraction(1, 2))
    if looks and is_half and Fraction(size) * 10**decimals < Fraction(product):
        goes_up = False
    return (whole + goes_up) / power
