"""The input rows a greatest or a least must be answered on."""

from __future__ import annotations

from fractions import Fraction
from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, constant_of
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.nearest import numbers_around, shared_numbers
from scripts.form_requirements.types import NumberType


def extreme_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Equal numbers and the closest ones either side, small and as large as both types hold."""
    kinds: tuple[NumberType, ...] = tuple(requirement.columns.values())
    rows: list[Row] = []
    if len(kinds) > 1:
        for number in shared_numbers((kinds[0], kinds[1])):
            rows += product(*(numbers_around(number=number, kind=kind) for kind in kinds))
    else:
        for number in _written(requirement=requirement, step=step):
            rows += [(value,) for value in numbers_around(number=number, kind=kinds[0])]
    return [row for row in dict.fromkeys(rows) if are_held(requirement=requirement, row=row)]


def _written(*, requirement: Requirement, step: Step) -> list[Fraction]:
    """Each number written in the expression, and the same with the other sign."""
    found: list[Fraction] = []
    for operand in step.operands:
        text: str | None = constant_of(operand)
        if text is not None and column_of(operand=operand, requirement=requirement) is None:
            found += [Fraction(text), -Fraction(text)]
    return found
