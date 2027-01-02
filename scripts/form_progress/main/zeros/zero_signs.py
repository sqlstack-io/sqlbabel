"""Which zeros an expression can give in floating point on BigQuery."""

from __future__ import annotations

import math

from scripts.form_progress._helpers.steps import is_float_answer
from scripts.form_progress.constants import (
    AS_FLOAT,
    BOTH_ZEROS,
    FLOAT_DIVIDES,
    FLOAT_EXTREMES,
    FLOAT_OPERATIONS,
    GAMMA,
    KEEPS_SIGN,
    LIST_PRODUCT,
    MINUS,
    NEGATE_FLOAT,
    NO_ZERO_ANSWERS,
    PASSES_ZERO_ON,
    PLUS,
    POWER,
    REPLACE_FLOAT,
    ROUND_DECIMALS,
    ROUND_FLOAT,
    ROUND_TENS,
    ROUNDING,
    SIGN_FLOAT,
    ZERO,
)
from scripts.form_progress.main.zeros.can_be_odd import can_be_odd
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand
from scripts.form_requirements.constants import ADD, DOWN, MULTIPLY


def zero_signs(*, operand: Operand, requirement: Requirement) -> frozenset[str]:
    """Any of plus and minus. BigQuery stores -0 as 0, so a column never holds one."""
    if not is_float_answer(operand=operand, requirement=requirement):
        return frozenset()
    if not isinstance(operand, Step):
        if operand in requirement.columns:
            return frozenset({PLUS})
        number: float = float(operand)
        return frozenset() if number else frozenset({MINUS if _is_minus(number) else PLUS})
    asked: str = operand.operation
    if asked in NO_ZERO_ANSWERS:
        return frozenset()
    sides: list[frozenset[str]] = [
        zero_signs(operand=one, requirement=requirement) for one in operand.operands
    ]
    is_rounding: bool = asked in (ROUND_FLOAT, ROUND_DECIMALS, ROUND_TENS)
    if (is_rounding or asked == SIGN_FLOAT) and operand.settings[ZERO] != KEEPS_SIGN:
        return frozenset({PLUS})
    if is_rounding:
        is_down: bool = asked == ROUND_FLOAT and operand.settings[ROUNDING] == DOWN
        return sides[0] | {PLUS} if is_down else BOTH_ZEROS
    if asked == AS_FLOAT:
        return sides[0] or frozenset({PLUS})
    if asked in PASSES_ZERO_ON:
        return sides[0]
    if asked in (REPLACE_FLOAT, *FLOAT_EXTREMES):
        return sides[0] | sides[1]
    if asked == NEGATE_FLOAT:
        return frozenset(MINUS if sign == PLUS else PLUS for sign in sides[0])
    if asked == POWER:
        is_odd: bool = can_be_odd(exponent=operand.operands[1], requirement=requirement)
        return BOTH_ZEROS if is_odd else frozenset({PLUS})
    if asked in (GAMMA, LIST_PRODUCT, *FLOAT_DIVIDES):
        return BOTH_ZEROS
    operator: str | None = FLOAT_OPERATIONS.get(asked)
    if operator == MULTIPLY:
        return BOTH_ZEROS
    if operator is not None:
        other: str = MINUS if operator == ADD else PLUS
        is_minus: bool = MINUS in sides[0] and other in sides[1]
        return BOTH_ZEROS if is_minus else frozenset({PLUS})
    return frozenset({PLUS})


def _is_minus(number: float) -> bool:
    return math.copysign(1.0, number) < 0
