"""The input rows a remainder of floating-point numbers must be answered on."""

from __future__ import annotations

import math
from itertools import product

from scripts.form_progress._helpers.steps import column_of, constant_of
from scripts.form_progress.constants import HARD_REMAINDERS, WHOLE_FROM
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row


def remainder_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Where the two rules differ, where a step is past the limits, and both sides of a multiple."""
    names: list[str] = list(requirement.columns)
    sides: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in step.operands
    ]
    if sides == names:
        pairs: product[tuple[tuple[float, float], int]] = product(HARD_REMAINDERS, (1, -1))
        return [(repr(sign * left), repr(right)) for (left, right), sign in pairs]
    written: str | None = constant_of(step.operands[1])
    if sides != [*names, None] or written is None or not float(written):
        return []
    values: list[float] = []
    for count in (1, 2, 3, 7, 1001, *WHOLE_FROM):
        multiple: float = abs(float(written)) * count
        values += [math.nextafter(multiple, 0), multiple, math.nextafter(multiple, math.inf)]
    finite: list[float] = [value for value in values if math.isfinite(value)]
    return [(repr(sign * value),) for value, sign in product(finite, (1, -1))]
