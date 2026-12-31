"""What one floating-point operation gives."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements._helpers.floats import exact_power, nearest_float
from scripts.form_requirements.constants import ADD, MULTIPLY, POWER, QUOTIENT
from scripts.form_requirements.models import FloatResult, FloatType


def float_result(*, operator: str, left: float, right: float, kind: FloatType) -> FloatResult:
    """The exact answer rounded once to `kind`, or what IEEE 754 says where there is none."""
    if operator == POWER:
        return exact_power(base=left, exponent=right, kind=kind)
    if not (math.isfinite(left) and math.isfinite(right)) or not left or not right:
        return FloatResult(number=_special(operator=operator, left=left, right=right), past=False)
    one, other = Fraction(left), Fraction(right)
    exact: Fraction = {
        ADD: one + other,
        MULTIPLY: one * other,
        QUOTIENT: one / other,
    }.get(operator, one - other)
    if not exact:
        return FloatResult(number=0.0, past=False)
    number: float = nearest_float(value=exact, kind=kind)
    return FloatResult(number=number, past=math.isinf(number) or number == 0)


def _special(*, operator: str, left: float, right: float) -> float:
    """A zero, an infinity or a NaN on one side."""
    if operator == ADD:
        return left + right
    if operator == MULTIPLY:
        return left * right
    if operator != QUOTIENT:
        return left - right
    if right:
        return left / right
    if not left or math.isnan(left):
        return math.nan
    return math.copysign(math.inf, math.copysign(1, left) * math.copysign(1, right))
