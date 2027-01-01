"""Whether the source may have answered without noticing a divide by zero."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import worked_float
from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import (
    BESIDE_ZERO,
    DIVIDE_BY_ZERO,
    DIVIDES,
    ERROR,
    ERROR_EVEN_FOR_NULL,
    FLOAT_DIVIDE,
    ON_ZERO,
)
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Row, Values


def misses_zero(*, requirement: Requirement, row: Row, pair: tuple[Answer, Answer]) -> bool:
    """The source gave NULL, or 0 where marked, at a divide by zero the other noticed."""
    own, theirs = pair
    if theirs != {"error": DIVIDE_BY_ZERO} or isinstance(own, dict):
        return False
    if own is not None and float(own):
        return False
    values: Values = values_of(requirement=requirement, row=row)
    inside: list[Step] = []
    for step in steps_of(requirement.asks):
        if step.hides == BESIDE_ZERO or (step.hides and own is None):
            inside += steps_of(step)[1:]
    return any(
        _is_over_zero(step=step, values=values, requirement=requirement)
        for step in inside
        if step.operation in (*DIVIDES, FLOAT_DIVIDE)
    )


def _is_over_zero(*, step: Step, values: Values, requirement: Requirement) -> bool:
    """Whether it fails there. NULL over zero is NULL, and a safe divide never fails."""
    if step.operation == FLOAT_DIVIDE:
        return (
            DIVIDE_BY_ZERO
            in worked_float(operand=step, values=values, requirement=requirement).errors
        )
    if step.settings[ON_ZERO] not in (ERROR, ERROR_EVEN_FOR_NULL):
        return False
    dividend, divisor = (
        worked_out(operand=one, values=values, requirement=requirement).number
        for one in step.operands
    )
    return dividend is not None and divisor == 0
