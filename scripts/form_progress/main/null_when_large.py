"""Whether a safe divide gave NULL because its answer is too large."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import NULL_OR_TOO_LARGE, ON_ZERO, OUT_OF_RANGE
from scripts.form_progress.models import Requirement, Worked
from scripts.form_progress.types import Answer, Row, Values


def is_null_when_large(*, requirement: Requirement, row: Row, pair: tuple[Answer, Answer]) -> bool:
    """The source gives NULL there, and the other fails or gives the right number."""
    own, theirs = pair
    if own is not None or theirs is None:
        return False
    values: Values = values_of(requirement=requirement, row=row)
    if not any(
        worked_out(operand=step, values=values, requirement=requirement, keeps_large=True).too_large
        and not any(
            worked_out(operand=one, values=values, requirement=requirement).too_large
            for one in step.operands
        )
        for step in steps_of(requirement.asks)
        if step.settings.get(ON_ZERO) == NULL_OR_TOO_LARGE
    ):
        return False
    if theirs == {"error": OUT_OF_RANGE}:
        return True
    right: Worked = worked_out(
        operand=requirement.asks, values=values, requirement=requirement, keeps_large=True
    )
    return isinstance(theirs, str) and Fraction(theirs) == right.number
