"""What is left of one floating-point number once another is taken from it."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import ADD, MULTIPLY, QUOTIENT, SUBTRACT
from scripts.form_requirements.main.floats.float_result import float_result
from scripts.form_requirements.models import FloatResult, FloatType


def remainder_steps(
    *, left: float, right: float, kind: FloatType, is_exact: bool, moves_up: bool
) -> tuple[FloatResult, ...]:
    """Every step, with the answer last. An exact one has no other. Below zero one may move up."""
    if is_exact:
        exact: float = _exact_rest(left=left, right=right)
        if moves_up and exact < 0:
            exact = _exact_rest(left=exact + right, right=right)
        return (FloatResult(number=exact, past=False),)
    quotient: FloatResult = float_result(operator=QUOTIENT, left=left, right=right, kind=kind)
    whole: float = quotient.number
    if math.isfinite(whole):
        whole = math.copysign(float(math.trunc(whole)), whole)
    taken: FloatResult = float_result(operator=MULTIPLY, left=right, right=whole, kind=kind)
    rest: FloatResult = float_result(operator=SUBTRACT, left=left, right=taken.number, kind=kind)
    if moves_up and rest.number < 0:
        moved: FloatResult = float_result(
            operator=ADD, left=rest.number, right=abs(right), kind=kind
        )
        return (quotient, taken, rest, moved)
    return (quotient, taken, rest)


def _exact_rest(*, left: float, right: float) -> float:
    """As C's `fmod` gives it, with the sign of `left`."""
    if math.isnan(right) or not math.isfinite(left) or not right:
        return math.nan
    if math.isinf(right):
        return left
    one, other = abs(Fraction(left)), abs(Fraction(right))
    return math.copysign(float(one - one // other * other), left)
