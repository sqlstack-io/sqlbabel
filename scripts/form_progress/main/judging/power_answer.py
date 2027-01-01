"""What a power gives, with the rules one warehouse has for it."""

from __future__ import annotations

import math

from scripts.form_progress.constants import (
    ERROR,
    INVALID_POWER,
    MINUS_INFINITY_TO_FRACTION,
    NAN_WORD,
    NEGATIVE_TO_FRACTION,
    NEGATIVE_TO_NAN,
    NULL_PAST,
    ONE,
    ZERO_POWER,
    ZERO_TO_MINUS_INFINITY,
    ZERO_TO_NEGATIVE,
)
from scripts.form_progress.models import Step
from scripts.form_requirements.main.floats.float_result import float_result
from scripts.form_requirements.models import FloatResult, FloatType


def power_answer(
    *, step: Step, base: float, exponent: float, kind: FloatType
) -> tuple[FloatResult | None, str | None]:
    """The answer or NULL, and the failure in its place if the warehouse has one."""
    rule: str | None = _rule(base=base, exponent=exponent)
    setting: str | None = step.settings[rule] if rule else None
    failure: str = (
        ZERO_POWER if rule in (ZERO_TO_NEGATIVE, ZERO_TO_MINUS_INFINITY) else INVALID_POWER
    )
    if setting == NULL_PAST:
        return None, None
    if setting == NAN_WORD:
        return FloatResult(number=math.nan, past=False), None
    return (
        float_result(operator=step.operation, left=base, right=exponent, kind=kind),
        failure if setting == ERROR else None,
    )


def _rule(*, base: float, exponent: float) -> str | None:
    """Which of the cases warehouses do not agree on this is."""
    if base == 0 and exponent < 0:
        return ZERO_TO_MINUS_INFINITY if math.isinf(exponent) else ZERO_TO_NEGATIVE
    if base < 0 and math.isnan(exponent):
        return NEGATIVE_TO_NAN
    if base < 0 and math.isfinite(exponent) and not exponent.is_integer():
        return MINUS_INFINITY_TO_FRACTION if math.isinf(base) else NEGATIVE_TO_FRACTION
    if (base == 1 and math.isnan(exponent)) or (abs(base) == 1 and math.isinf(exponent)):
        return ONE
    return None
