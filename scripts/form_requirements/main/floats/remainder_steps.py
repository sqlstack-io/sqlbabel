"""What is left of one floating-point number once another is taken from it."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import MULTIPLY, QUOTIENT, SUBTRACT
from scripts.form_requirements.main.floats.float_result import float_result
from scripts.form_requirements.models import FloatResult, FloatType


def remainder_steps(
    *, left: float, right: float, kind: FloatType, is_exact: bool
) -> tuple[FloatResult, ...]:
    """Every step, with the answer last. An exact one has no other: no digit is lost on the way."""
    if is_exact:
        return (FloatResult(number=_exact_rest(left=left, right=right), past=False),)
    quotient: FloatResult = float_result(operator=QUOTIENT, left=left, right=right, kind=kind)
    whole: float = quotient.number
    if math.isfinite(whole):
        whole = math.copysign(float(math.trunc(whole)), whole)
    taken: FloatResult = float_result(operator=MULTIPLY, left=right, right=whole, kind=kind)
    rest: FloatResult = float_result(operator=SUBTRACT, left=left, right=taken.number, kind=kind)
    return (quotient, taken, rest)


def _exact_rest(*, left: float, right: float) -> float:
    """As C's `fmod` gives it, with the sign of `left`."""
    if math.isnan(right) or not math.isfinite(left) or not right:
        return math.nan
    if math.isinf(right):
        return left
    one, other = abs(Fraction(left)), abs(Fraction(right))
    return math.copysign(float(one - one // other * other), left)
