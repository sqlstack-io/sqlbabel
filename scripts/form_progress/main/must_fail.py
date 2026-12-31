"""Whether a floating-point expression has to fail on a row."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import worked_float
from scripts.form_progress._helpers.steps import kind_of
from scripts.form_progress.constants import OUT_OF_RANGE
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Operand, Values
from scripts.form_requirements.models import FloatType


def must_fail(*, operand: Operand, values: Values, requirement: Requirement) -> bool:
    """Beside NULL, a number too large may go unnoticed, and in a marked step any failure may."""
    if not isinstance(operand, Step) or not isinstance(
        kind_of(operand=operand, requirement=requirement), FloatType
    ):
        return False
    if not worked_float(operand=operand, values=values, requirement=requirement).errors:
        return False
    sides: list[tuple[Operand, WorkedFloat]] = [
        (one, worked_float(operand=one, values=values, requirement=requirement))
        for one in operand.operands
        if isinstance(kind_of(operand=one, requirement=requirement), FloatType)
    ]
    if not any(side.errors for _, side in sides):
        return True
    has_null: bool = any(side.number is None and not side.errors for _, side in sides)
    return any(
        must_fail(operand=one, values=values, requirement=requirement)
        for one, side in sides
        if not (has_null and (operand.hides or side.errors == {OUT_OF_RANGE}))
    )
