"""A floating-point number rounded to a whole one."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements._helpers.rounded import signed_rounded


def rounded_float(*, value: float, rounding: str, keeps_sign: bool) -> float:
    """The exact whole number, which every width holds. A zero has the value's sign, or none."""
    if not math.isfinite(value):
        return value
    size: float = abs(float(signed_rounded(value=Fraction(value), decimals=0, rounding=rounding)))
    if size == 0 and not keeps_sign:
        return 0.0
    return math.copysign(size, value)
