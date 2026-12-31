"""Whether the source may have answered without noticing a divide by zero."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import DIVIDE, DIVIDE_BY_ZERO
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Row, Values


def misses_zero(*, requirement: Requirement, row: Row, pair: tuple[Answer, Answer]) -> bool:
    """The source gave NULL or 0, the other failed, and a marked operand divides by zero."""
    own, theirs = pair
    if theirs != {"error": DIVIDE_BY_ZERO} or isinstance(own, dict):
        return False
    if own is not None and Fraction(own):
        return False
    values: Values = values_of(requirement=requirement, row=row)
    inside: list[Step] = []
    for step in steps_of(requirement.asks):
        if step.hides:
            inside += steps_of(step)[1:]
    return any(
        _is_over_zero(step=step, values=values, requirement=requirement)
        for step in inside
        if step.operation == DIVIDE
    )


def _is_over_zero(*, step: Step, values: Values, requirement: Requirement) -> bool:
    """A NULL over zero is NULL, which hides nothing."""
    dividend, divisor = (
        worked_out(operand=one, values=values, requirement=requirement).number
        for one in step.operands
    )
    return dividend is not None and divisor == 0
