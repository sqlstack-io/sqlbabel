"""Whether another warehouse has the answer where ClickHouse's gcd or lcm fails."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import OUT_OF_RANGE
from scripts.form_progress.main.judging.has_room import has_room
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Row, Values
from scripts.form_requirements.models import WholeType


def is_common_answered(*, requirement: Requirement, row: Row, theirs: Answer, target: str) -> bool:
    """Whether `target` gives the right number there, or fails because it has no room for one."""
    values: Values = values_of(requirement=requirement, row=row)
    if theirs == {"error": OUT_OF_RANGE}:
        return any(
            _is_past(step=step, values=values, requirement=requirement, target=target)
            for step in steps_of(requirement.asks)
        )
    right: Fraction | None = worked_out(
        operand=requirement.asks, values=values, requirement=requirement
    ).number
    return isinstance(theirs, str) and Fraction(theirs) == right


def _is_past(*, step: Step, values: Values, requirement: Requirement, target: str) -> bool:
    """Whether the right number of this step does not fit where `target` writes it."""
    number: Fraction | None = worked_out(
        operand=step, values=values, requirement=requirement
    ).number
    return (
        number is not None
        and isinstance(step.result, WholeType)
        and not has_room(target=target, kind=step.result, number=int(number))
    )
