"""Whether a target gave NULL for the square root of a divide that is minus infinity there."""

from __future__ import annotations

import math

from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress.constants import (
    BELOW_ZERO,
    FLOAT_DIVIDE,
    NULL_BELOW_ZERO,
    OUT_OF_RANGE,
    SQUARE_ROOT,
)
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Operand, Row, Values


def root_past_limits(*, requirement: Requirement, row: Row, pair: tuple[Answer, Answer]) -> bool:
    """The source fails on the divide itself: of two finite columns, rounded to minus infinity."""
    root: Operand = requirement.asks
    if pair != ({"error": OUT_OF_RANGE}, None) or not isinstance(root, Step):
        return False
    if root.operation != SQUARE_ROOT or root.settings[BELOW_ZERO] != NULL_BELOW_ZERO:
        return False
    divide: Operand = root.operands[0]
    if not isinstance(divide, Step) or divide.operation != FLOAT_DIVIDE:
        return False
    values: Values = values_of(requirement=requirement, row=row)
    sides: list[float] = [
        float(values[side] or "nan")
        for side in divide.operands
        if isinstance(side, str) and side in values
    ]
    if len(sides) != len(divide.operands) or not all(map(math.isfinite, sides)) or not sides[1]:
        return False
    return sides[0] / sides[1] == -math.inf
