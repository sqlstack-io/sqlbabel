"""Whether a cast is asked for a number its type cannot hold."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import CAST_WHOLE, ERROR, NULL_PAST, PAST
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Values
from scripts.form_requirements._helpers.wholes import holds
from scripts.form_requirements.models import WholeType


def is_cast_past(*, requirement: Requirement, values: Values, on_source: bool) -> bool:
    """Whether one must fail there. Only the source may wrap round, and its sums may have too."""
    for step in steps_of(requirement.asks):
        setting: str | None = step.settings.get(PAST)
        if step.operation != CAST_WHOLE or setting == NULL_PAST:
            continue
        if on_source and setting != ERROR:
            continue
        number: Fraction | None = worked_out(
            operand=step.operands[0], values=values, requirement=requirement, wraps=on_source
        ).number
        if (
            number is not None
            and isinstance(step.result, WholeType)
            and not holds(kind=step.result, number=int(number))
        ):
            return True
    return False
