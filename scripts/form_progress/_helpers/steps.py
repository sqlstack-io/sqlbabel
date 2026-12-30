"""The operations inside an expression, and the type of each part."""

from __future__ import annotations

from scripts.form_progress.constants import NEGATE
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand
from scripts.form_requirements.models import DecimalType


def steps_of(operand: Operand) -> tuple[Step, ...]:
    """Every operation, the outer ones first."""
    if not isinstance(operand, Step):
        return ()
    found: list[Step] = [operand]
    for one in operand.operands:
        found += steps_of(one)
    return tuple(found)


def kind_of(*, operand: Operand, requirement: Requirement) -> DecimalType | None:
    """`None` when the values decide it."""
    if not isinstance(operand, Step):
        return requirement.columns.get(operand, requirement.constant_type)
    if operand.operation == NEGATE:
        return kind_of(operand=operand.operands[0], requirement=requirement)
    return operand.result
