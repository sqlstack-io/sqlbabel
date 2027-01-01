"""Whether a safe floating-point step gave NULL because its answer is too large."""

from __future__ import annotations

from dataclasses import replace

from scripts.form_progress._helpers.floats import worked_float
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import ERROR_OR_ZERO, NULL_OR_ZERO, OUT_OF_RANGE, PAST
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Answer, Row, Values


def is_null_float(*, requirement: Requirement, row: Row, pair: tuple[Answer, Answer]) -> bool:
    """The source gives NULL there, and the other fails."""
    own, theirs = pair
    if own is not None or theirs != {"error": OUT_OF_RANGE}:
        return False
    values: Values = values_of(requirement=requirement, row=row)
    return any(
        _is_too_large_itself(step=step, values=values, requirement=requirement)
        for step in steps_of(requirement.asks)
        if step.settings.get(PAST) == NULL_OR_ZERO
    )


def _is_too_large_itself(*, step: Step, values: Values, requirement: Requirement) -> bool:
    """Whether its own answer does not fit, though neither side is NULL and nothing in it fails."""
    sides: list[WorkedFloat] = [
        worked_float(operand=one, values=values, requirement=requirement) for one in step.operands
    ]
    if any(side.number is None or side.errors for side in sides):
        return False
    plain: Step = replace(step, settings=step.settings | {PAST: ERROR_OR_ZERO})
    worked: WorkedFloat = worked_float(operand=plain, values=values, requirement=requirement)
    return OUT_OF_RANGE in worked.errors
