"""The input rows a whole number's digits must be answered on."""

from __future__ import annotations

from itertools import product

from scripts.form_progress._helpers.steps import column_of
from scripts.form_progress.constants import BASE, BINARY, HEX, REPLACE_WHOLE, REPLACED
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand, Row
from scripts.form_requirements._helpers.wholes import holds
from scripts.form_requirements.models import WholeType
from scripts.form_requirements.types import NumberType


def digit_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Every digit, and both sides of each width and of each power of the base, or of 16 for 2."""
    operand: Operand = step.operands[0]
    base: int = step.settings[BASE]
    numbers: set[int] = {digit * base + digit for digit in range(base)}
    if isinstance(operand, Step) and operand.operation == REPLACE_WHOLE:
        numbers |= {int(operand.settings[REPLACED]) + more for more in (0, 1, 2)}
        operand = operand.operands[0]
    name: str | None = column_of(operand=operand, requirement=requirement)
    if name is None or len(requirement.columns) > 1:
        return []
    kind: NumberType = requirement.columns[name]
    if not isinstance(kind, WholeType):
        return []
    edges: set[int] = {1 << bits for bits in (4, 7, 8, 12, 15, 16, 21, 31, 32, 42, 63, 64, 127)}
    step_base: int = HEX if base == BINARY else base
    power: int = step_base
    while power < 1 << kind.bits:
        edges.add(power)
        power *= step_base
    numbers |= {edge + near for edge, near in product(edges, (-1, 0, 1))}
    held: list[int] = sorted({*numbers, *(-number for number in numbers)})
    return [(str(number),) for number in held if holds(kind=kind, number=number)]
