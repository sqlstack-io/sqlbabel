"""Whether a safe step gave NULL because its answer is too large."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import (
    COMMON,
    NULL_OR_TOO_LARGE,
    NULL_PAST,
    NULL_STEPS,
    ON_ZERO,
    OUT_OF_RANGE,
    PAST,
    ROUND,
    ROUND_WHOLE,
    STEPS,
)
from scripts.form_progress.models import Requirement, Step, Worked
from scripts.form_progress.types import Answer, Row, Values


def is_null_when_large(*, requirement: Requirement, row: Row, pair: tuple[Answer, Answer]) -> bool:
    """The source gives NULL there, and the other fails or gives the right number."""
    own, theirs = pair
    if own is not None or theirs is None:
        return False
    values: Values = values_of(requirement=requirement, row=row)
    safe: list[Step] = [
        step
        for step in steps_of(requirement.asks)
        if step.settings.get(ON_ZERO) == NULL_OR_TOO_LARGE
        or step.settings.get(STEPS) == NULL_STEPS
        or (
            step.operation in (ROUND, ROUND_WHOLE, *COMMON) and step.settings.get(PAST) == NULL_PAST
        )
    ]
    if not any(
        _is_too_large_itself(step=step, values=values, requirement=requirement) for step in safe
    ):
        return False
    if theirs == {"error": OUT_OF_RANGE}:
        return True
    right: Worked = worked_out(
        operand=requirement.asks, values=values, requirement=requirement, keeps_large=True
    )
    return isinstance(theirs, str) and Fraction(theirs) == right.number


def _is_too_large_itself(*, step: Step, values: Values, requirement: Requirement) -> bool:
    """Whether its answer does not fit, though both its sides do."""
    if any(
        worked_out(operand=one, values=values, requirement=requirement).too_large
        for one in step.operands
    ):
        return False
    return worked_out(
        operand=step, values=values, requirement=requirement, keeps_large=True
    ).too_large
