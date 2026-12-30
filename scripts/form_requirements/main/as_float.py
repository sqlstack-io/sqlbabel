"""An exact number as floating point."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements._helpers.floats import nearest_float, to_digits
from scripts.form_requirements.constants import (
    EXTENDED_DIGITS,
    LONG_DIGITS_THEN_DIVIDE,
    NEAREST,
)
from scripts.form_requirements.models import FloatType


def as_float(*, value: Fraction, decimals: int, rule: str, kind: FloatType) -> float:
    """`rule` says whether the value is rounded once, or its digits first and then the quotient."""
    if rule == NEAREST:
        return nearest_float(value=value, kind=kind)
    digits: Fraction = value * 10**decimals
    if rule == LONG_DIGITS_THEN_DIVIDE:
        digits = to_digits(value=digits, digits=EXTENDED_DIGITS)
    top: float = nearest_float(value=digits, kind=kind)
    power: float = nearest_float(value=Fraction(10**decimals), kind=kind)
    return nearest_float(value=Fraction(top) / Fraction(power), kind=kind)
