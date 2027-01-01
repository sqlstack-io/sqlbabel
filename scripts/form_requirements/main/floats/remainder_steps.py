"""What is left of one floating-point number once another is taken from it."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import MULTIPLY, QUOTIENT, SUBTRACT
from scripts.form_requirements.main.floats.float_result import float_result
from scripts.form_requirements.models import FloatResult, FloatType


def exact_rest(*, left: float, right: float) -> float:
    """As C's `fmod` gives it: no digit is lost, and the answer has the sign of `left`."""
    if math.isnan(right) or not math.isfinite(left) or not right:
        return math.nan
    if math.isinf(right):
        return left
    one, other = abs(Fraction(left)), abs(Fraction(right))
    return math.copysign(float(one - one // other * other), left)


def divided_rest(*, left: float, right: float, kind: FloatType) -> tuple[FloatResult, ...]:
    """The quotient, `right` times what is before its point, and `left` less that, in order."""
    quotient: FloatResult = float_result(operator=QUOTIENT, left=left, right=right, kind=kind)
    whole: float = quotient.number
    if math.isfinite(whole):
        whole = math.copysign(float(math.trunc(whole)), whole)
    taken: FloatResult = float_result(operator=MULTIPLY, left=right, right=whole, kind=kind)
    return (
        quotient,
        taken,
        float_result(operator=SUBTRACT, left=left, right=taken.number, kind=kind),
    )
