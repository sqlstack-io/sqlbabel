"""Where a ClickHouse cast to a type that is not Nullable fails on NULL."""

from __future__ import annotations

from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import CAST_WHOLE, CHECKED_NULL, ERROR
from scripts.form_progress.main.casts.is_clean_null import is_clean_null
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Values


def is_cast_of_null(*, requirement: Requirement, values: Values) -> bool:
    """Whether one is given a NULL that no failure inside it stands for."""
    return any(
        is_clean_null(operand=step.operands[0], values=values, requirement=requirement)
        for step in steps_of(requirement.asks)
        if step.operation == CAST_WHOLE and step.settings[CHECKED_NULL] == ERROR
    )
