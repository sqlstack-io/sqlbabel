"""The input rows a maths function must be answered on."""

from __future__ import annotations

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of
from scripts.form_progress.constants import HARD_NUMBERS
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements.models import FloatType


def maths_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Numbers at the ends of what the function takes, and those measured furthest off."""
    names: list[str] = list(requirement.columns)
    sides: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in step.operands
    ]
    if not all(isinstance(kind, FloatType) for kind in requirement.columns.values()):
        return []
    rows: list[Row] = []
    for numbers in HARD_NUMBERS[step.operation]:
        values: dict[str | None, str] = dict(zip(sides, numbers, strict=True))
        if all(name in values for name in names):
            rows.append(tuple(values[name] for name in names))
    return [row for row in rows if are_held(requirement=requirement, row=row)]
