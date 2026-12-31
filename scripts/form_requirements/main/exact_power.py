"""One floating-point number to the power of another, worked out exactly and rounded once."""

from __future__ import annotations

import math
from decimal import Context, Decimal
from fractions import Fraction

from scripts.form_requirements._helpers.floats import nearest_float
from scripts.form_requirements.constants import FAR_PAST, FIRST_PRECISION, MOST_EXACT_BITS
from scripts.form_requirements.models import FloatResult, FloatType


def exact_power(*, base: float, exponent: float, kind: FloatType) -> FloatResult:
    """What C's `pow` says, with the exact answer rounded once to `kind`."""
    is_odd: bool = math.isfinite(exponent) and exponent % 2 == 1
    if exponent == 0 or base == 1:
        return FloatResult(number=1.0, past=False)
    if math.isnan(base) or math.isnan(exponent):
        return FloatResult(number=math.nan, past=False)
    size: float = abs(base)
    sign: float = -1.0 if is_odd and math.copysign(1, base) < 0 else 1.0
    if math.isinf(exponent) or math.isinf(base) or not base:
        grows: bool = (size > 1) == (exponent > 0)
        limit: float = 1.0 if size == 1 else math.inf if grows else 0.0
        return FloatResult(number=sign * limit, past=False)
    if base < 0 and not exponent.is_integer():
        return FloatResult(number=math.nan, past=False)
    number: float = _rounded(size=size, exponent=exponent, kind=kind)
    return FloatResult(number=sign * number, past=math.isinf(number) or number == 0)


def _rounded(*, size: float, exponent: float, kind: FloatType) -> float:
    """`size` to the power, above zero. More digits are used until they settle the rounding."""
    power: Fraction = Fraction(exponent)
    root: Fraction | None = _exact_root(
        value=Fraction(size), halvings=power.denominator.bit_length() - 1
    )
    if root is not None:
        bits: int = max(root.numerator.bit_length(), root.denominator.bit_length())
        if abs(power.numerator) * bits <= MOST_EXACT_BITS:
            return nearest_float(value=root**power.numerator, kind=kind)
    digits: int = FIRST_PRECISION
    while True:
        context: Context = Context(prec=digits)
        logarithm: Decimal = context.multiply(context.ln(Decimal(size)), Decimal(exponent))
        if abs(logarithm) > FAR_PAST:
            return math.inf if logarithm > 0 else 0.0
        near: Fraction = Fraction(context.exp(logarithm))
        slack: Fraction = near / 10 ** (digits // 2)
        ends: set[float] = {nearest_float(value=near + part, kind=kind) for part in (-slack, slack)}
        if len(ends) == 1:
            return ends.pop()
        digits *= 2


def _exact_root(*, value: Fraction, halvings: int) -> Fraction | None:
    """The square root taken this many times, when each one is exact."""
    for _ in range(halvings):
        top, bottom = math.isqrt(value.numerator), math.isqrt(value.denominator)
        if top**2 != value.numerator or bottom**2 != value.denominator:
            return None
        value = Fraction(top, bottom)
    return value
