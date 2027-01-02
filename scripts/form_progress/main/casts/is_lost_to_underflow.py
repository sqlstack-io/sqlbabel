"""Where PostgreSQL fails on a calculation inside a cast, because its answer rounds to zero."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import CAST_FLOAT, OUT_OF_RANGE
from scripts.form_progress.main.casts.float_inside_cast import float_inside_cast
from scripts.form_progress.models import Requirement, Worked, WorkedFloat
from scripts.form_progress.types import Answer, Row, Values


def is_lost_to_underflow(
    *, requirement: Requirement, row: Row, pair: tuple[Answer, Answer]
) -> bool:
    """Whether the source has the right number there. A zero that is exact fails nowhere."""
    own, theirs = pair
    if not isinstance(own, str) or theirs != {"error": OUT_OF_RANGE}:
        return False
    values: Values = values_of(requirement=requirement, row=row)
    right: Worked = worked_out(operand=requirement.asks, values=values, requirement=requirement)
    if right.too_large or Fraction(own) != right.number:
        return False
    for step in steps_of(requirement.asks):
        if step.operation != CAST_FLOAT:
            continue
        inside: WorkedFloat = float_inside_cast(
            operand=step.operands[0], values=values, requirement=requirement
        )
        if inside.past and inside.number == 0:
            return True
    return False
