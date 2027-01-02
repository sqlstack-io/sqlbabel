"""The input rows a power must be answered on."""

from __future__ import annotations

from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of
from scripts.form_progress.constants import (
    DECIMAL_POWER,
    HARD_POWERS,
    SPECIAL_BASES,
    SPECIAL_EXPONENTS,
)
from scripts.form_progress.main.powers.decimal_power_rows import decimal_power_rows
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements.models import FloatType


def power_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Every special base with every special exponent, and pairs that are hard to round."""
    if step.operation == DECIMAL_POWER:
        return decimal_power_rows(requirement=requirement, step=step)
    names: list[str] = list(requirement.columns)
    sides: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in step.operands
    ]
    if not all(isinstance(kind, FloatType) for kind in requirement.columns.values()):
        return []
    rows: list[Row] = []
    for pair in (*product(SPECIAL_BASES, SPECIAL_EXPONENTS), *HARD_POWERS):
        values: dict[str | None, str] = dict(zip(sides, pair, strict=True))
        if all(name in values for name in names):
            rows.append(tuple(values[name] for name in names))
    return [row for row in rows if are_held(requirement=requirement, row=row)]
