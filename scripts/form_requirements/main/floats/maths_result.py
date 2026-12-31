"""What a maths function gives, worked out without the platform's own functions."""

from __future__ import annotations

import math
from collections.abc import Callable
from decimal import Context, Decimal
from fractions import Fraction

from scripts.form_requirements._helpers.floats import nearest_float
from scripts.form_requirements._helpers.series import log_of_one_plus, wave
from scripts.form_requirements.constants import (
    COSECANT,
    FIRST_PRECISION,
    LOG_OF_ONE_PLUS,
    LONG_SIDE,
)
from scripts.form_requirements.models import FloatResult, FloatType


def maths_result(*, function: str, numbers: list[float], kind: FloatType) -> FloatResult:
    """The exact answer rounded once to `kind`, or what C says where there is none."""
    first: float = numbers[0]
    if function == LONG_SIDE:
        if any(math.isinf(number) for number in numbers):
            return FloatResult(number=math.inf, past=False)
        if any(math.isnan(number) for number in numbers) or not any(numbers):
            return FloatResult(number=math.nan if any(numbers) else 0.0, past=False)
        return _settled(
            work=lambda context: _long_side(numbers=numbers, context=context), kind=kind
        )
    if math.isnan(first):
        return FloatResult(number=first, past=False)
    if function == LOG_OF_ONE_PLUS:
        if first <= -1 or math.isinf(first) or not first:
            special: float = math.nan if first < -1 else -math.inf if first == -1 else first
            return FloatResult(number=special, past=False)
        return _settled(
            work=lambda context: log_of_one_plus(number=first, context=context), kind=kind
        )
    if math.isinf(first):
        return FloatResult(number=math.nan, past=False)
    is_sine: bool = function == COSECANT
    if not first:
        return FloatResult(number=math.copysign(math.inf, first) if is_sine else 1.0, past=False)
    return _settled(
        work=lambda context: context.divide(
            Decimal(1), wave(angle=first, is_sine=is_sine, context=context)
        ),
        kind=kind,
    )


def _settled(*, work: Callable[[Context], Decimal], kind: FloatType) -> FloatResult:
    """More digits are used until they settle the rounding."""
    digits: int = FIRST_PRECISION
    while True:
        near: Fraction = Fraction(work(Context(prec=digits)))
        slack: Fraction = abs(near) / 10 ** (digits // 2)
        ends: set[float] = {nearest_float(value=near + part, kind=kind) for part in (-slack, slack)}
        if len(ends) == 1:
            number: float = ends.pop()
            return FloatResult(number=number, past=math.isinf(number) or number == 0)
        if digits > FIRST_PRECISION * 2:
            return FloatResult(number=nearest_float(value=near, kind=kind), past=False)
        digits *= 2


def _long_side(*, numbers: list[float], context: Context) -> Decimal:
    square: Fraction = sum((Fraction(number) ** 2 for number in numbers), Fraction(0))
    return context.sqrt(context.divide(Decimal(square.numerator), Decimal(square.denominator)))
