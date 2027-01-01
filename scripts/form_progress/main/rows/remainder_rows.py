"""The input rows a remainder of floating-point numbers must be answered on."""

from __future__ import annotations

import math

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
        return [
            (repr(sign * left), repr(right)) for left, right in HARD_REMAINDERS for sign in (1, -1)
        ]
    written: str | None = constant_of(step.operands[1])
    if sides != [*names, None] or written is None or not float(written):
        return []
    divisor: float = abs(float(written))
    multiples: list[float] = [divisor * count for count in (1, 2, 3, 7, 1001, *WHOLE_FROM)]
    values: list[float] = [
        value
        for multiple in multiples
        if math.isfinite(multiple)
        for value in (math.nextafter(multiple, 0), multiple, math.nextafter(multiple, math.inf))
        if math.isfinite(value)
    ]
    return [(repr(sign * value),) for value in values for sign in (1, -1)]
