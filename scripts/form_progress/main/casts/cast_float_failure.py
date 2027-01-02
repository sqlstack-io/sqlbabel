"""Why a floating-point number cannot be cast to a decimal."""

from __future__ import annotations

from scripts.form_progress._helpers.meaning import worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import CAST_FLOAT, DIVIDE_BY_ZERO, OUT_OF_RANGE
from scripts.form_progress.main.casts.float_inside_cast import float_inside_cast
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Operand, Values


def cast_float_failure(*, operand: Operand, values: Values, requirement: Requirement) -> str | None:
    """The error that a cast in `operand` must give: of the divide inside it, or its own."""
    for step in steps_of(operand):
        if step.operation != CAST_FLOAT:
            continue
        if float_inside_cast(
            operand=step.operands[0], values=values, requirement=requirement
        ).errors:
            return DIVIDE_BY_ZERO
        if worked_out(operand=step, values=values, requirement=requirement).too_large:
            return OUT_OF_RANGE
    return None
