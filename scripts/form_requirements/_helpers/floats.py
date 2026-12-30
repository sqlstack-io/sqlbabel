"""Floating-point numbers, worked out with exact fractions."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import DIGITS_OF, LARGEST_POWER, SMALLEST_POWER
from scripts.form_requirements.models import FloatType


def float_name(kind: FloatType) -> str:
    """Such as `float64`."""
    return f"float{kind.bits}"


def to_digits(*, value: Fraction, digits: int, smallest_power: int | None = None) -> Fraction:
    """The nearest number of this many binary digits, and of two as near, the even one."""
    if not value:
        return value
    size: Fraction = abs(value)
    power: int = size.numerator.bit_length() - size.denominator.bit_length()
    if size < Fraction(2) ** power:
        power -= 1
    last: int = power - digits + 1
    if smallest_power is not None:
        last = max(last, smallest_power)
    step: Fraction = Fraction(2) ** last
    return round(value / step) * step


def nearest_float(*, value: Fraction, kind: FloatType) -> float:
    """`value` rounded once. Past the largest one it is infinity."""
    found: Fraction = to_digits(
        value=value, digits=DIGITS_OF[kind.bits], smallest_power=SMALLEST_POWER[kind.bits]
    )
    if abs(found) >= Fraction(2) ** (LARGEST_POWER[kind.bits] + 1):
        return math.inf if value > 0 else -math.inf
    return float(found) or math.copysign(0, value.numerator)


def float_of(*, text: str, kind: FloatType) -> float:
    """The number a warehouse wrote as `text`."""
    number: float = float(text)
    if not math.isfinite(number) or number == 0:
        return number
    return nearest_float(value=Fraction(text), kind=kind)


def is_same_float(*, left: float, right: float) -> bool:
    """The same number with the same sign, zero's included. Every NaN is the same."""
    if math.isnan(left) or math.isnan(right):
        return math.isnan(left) and math.isnan(right)
    return left == right and math.copysign(1, left) == math.copysign(1, right)


def largest_float(kind: FloatType) -> float:
    """The largest finite one."""
    return math.ldexp(2 - math.ldexp(1, 1 - DIGITS_OF[kind.bits]), LARGEST_POWER[kind.bits])


def smallest_float(kind: FloatType) -> float:
    """The smallest one above zero."""
    return math.ldexp(1, SMALLEST_POWER[kind.bits])
