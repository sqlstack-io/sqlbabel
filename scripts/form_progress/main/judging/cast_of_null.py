"""Where a ClickHouse cast to a type that is not Nullable fails on NULL."""

from __future__ import annotations

from scripts.form_progress._helpers.meaning import divides_by_zero, worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import CAST_WHOLE, CHECKED_NULL, ERROR
from scripts.form_progress.models import Requirement, Worked
from scripts.form_progress.types import Operand, Values


def is_cast_of_null(*, requirement: Requirement, values: Values) -> bool:
    """Whether one is given a NULL that no failure inside it stands for."""
    return any(
        _is_clean_null(operand=step.operands[0], values=values, requirement=requirement)
        for step in steps_of(requirement.asks)
        if step.operation == CAST_WHOLE and step.settings[CHECKED_NULL] == ERROR
    )


def _is_clean_null(*, operand: Operand, values: Values, requirement: Requirement) -> bool:
    worked: Worked = worked_out(operand=operand, values=values, requirement=requirement)
    return (
        worked.number is None
        and not worked.too_large
        and not divides_by_zero(operand=operand, values=values, requirement=requirement)
    )
