"""Where a ClickHouse cast may fail on the number it keeps under a NULL."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import (
    CAST_WHOLE,
    CHECKED_NULL,
    KEPT_UNDER_NULL,
    NULL_OR_ERROR,
)
from scripts.form_progress.main.casts.is_clean_null import is_clean_null
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Values
from scripts.form_requirements._helpers.wholes import holds
from scripts.form_requirements.models import WholeType


def is_hidden_past(*, requirement: Requirement, values: Values) -> bool:
    """Whether one is NULL, and what was measured under that NULL gives a number past its type."""
    kept: Values = {
        name: KEPT_UNDER_NULL if value is None else value for name, value in values.items()
    }
    for step in steps_of(requirement.asks):
        if (
            step.operation != CAST_WHOLE
            or step.settings[CHECKED_NULL] != NULL_OR_ERROR
            or not is_clean_null(operand=step.operands[0], values=values, requirement=requirement)
        ):
            continue
        hidden: Fraction | None = worked_out(
            operand=step.operands[0], values=kept, requirement=requirement
        ).number
        if (
            hidden is not None
            and isinstance(step.result, WholeType)
            and not holds(kind=step.result, number=int(hidden))
        ):
            return True
    return False
