"""Whether a calculation is NULL, and no failure inside it stands for that."""

from __future__ import annotations

from scripts.form_progress._helpers.meaning import divides_by_zero, worked_out
from scripts.form_progress.models import Requirement, Worked
from scripts.form_progress.types import Operand, Values


def is_clean_null(*, operand: Operand, values: Values, requirement: Requirement) -> bool:
    """A NULL from a column, and not from a divide by zero or a number too large."""
    worked: Worked = worked_out(operand=operand, values=values, requirement=requirement)
    return (
        worked.number is None
        and not worked.too_large
        and not divides_by_zero(operand=operand, values=values, requirement=requirement)
    )
