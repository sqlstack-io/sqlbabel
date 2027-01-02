"""What a maths function gives, worked out without the platform's own functions."""

from __future__ import annotations

import math
from decimal import Decimal

from scripts.form_requirements._helpers.floats import exact_power, settled
from scripts.form_requirements._helpers.series import (
    error_function,
    gamma,
    log_gamma,
    log_of_one_plus,
    long_side,
    wave,
)
from scripts.form_requirements.constants import (
    COSECANT,
    ERROR_FUNCTION,
    ERROR_REST,
    FAR_FROM_ZERO,
    FAR_PAST_GAMMA,
    GAMMA,
    GAMMA_IS_ONE,
    LOG_GAMMA,
    LOG_OF_ONE_PLUS,
    LONG_SIDE,
    POWER_OF_TWO,
    TWO,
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
        return settled(work=lambda context: long_side(numbers=numbers, context=context), kind=kind)
    if math.isnan(first):
        return FloatResult(number=first, past=False)
    if function == POWER_OF_TWO:
        return exact_power(base=TWO, exponent=first, kind=kind)
    if function == LOG_OF_ONE_PLUS:
        if first <= -1 or math.isinf(first) or not first:
            special: float = math.nan if first < -1 else -math.inf if first == -1 else first
            return FloatResult(number=special, past=False)
        return settled(
            work=lambda context: log_of_one_plus(number=first, context=context), kind=kind
        )
    if function in (ERROR_FUNCTION, ERROR_REST):
        return _area(number=first, is_rest=function == ERROR_REST, kind=kind)
    if function in (GAMMA, LOG_GAMMA):
        return _factorial(number=first, is_log=function == LOG_GAMMA, kind=kind)
    if math.isinf(first):
        return FloatResult(number=math.nan, past=False)
    is_sine: bool = function == COSECANT
    if not first:
        return FloatResult(number=math.copysign(math.inf, first) if is_sine else 1.0, past=False)
    return settled(
        work=lambda context: context.divide(
            Decimal(1), wave(angle=first, is_sine=is_sine, context=context)
        ),
        kind=kind,
    )


def _area(*, number: float, is_rest: bool, kind: FloatType) -> FloatResult:
    """`erf` or `erfc`, which come to a whole number far from zero."""
    if abs(number) > FAR_FROM_ZERO:
        side: float = math.copysign(1.0, number)
        is_past: bool = is_rest and number > 0 and math.isfinite(number)
        return FloatResult(number=1 - side if is_rest else side, past=is_past)
    if not number:
        return FloatResult(number=1.0 if is_rest else number, past=False)
    return settled(
        work=lambda context: error_function(number=number, is_rest=is_rest, context=context),
        kind=kind,
    )


def _factorial(*, number: float, is_log: bool, kind: FloatType) -> FloatResult:
    """Gamma or its logarithm, for a number where gamma has a value."""
    if number == math.inf or (is_log and number in GAMMA_IS_ONE):
        return FloatResult(number=math.inf if number == math.inf else 0.0, past=False)
    if is_log:
        return settled(work=lambda context: log_gamma(number=number, context=context), kind=kind)
    if number > FAR_PAST_GAMMA:
        return FloatResult(number=math.inf, past=True)
    if number < -FAR_PAST_GAMMA:
        return FloatResult(number=0.0 if math.floor(number) % 2 == 0 else -0.0, past=True)
    return settled(work=lambda context: gamma(number=number, context=context), kind=kind)
