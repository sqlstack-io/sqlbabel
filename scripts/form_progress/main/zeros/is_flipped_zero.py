"""Whether an answer is wrong, and only for the sign that BigQuery can give a zero."""

from __future__ import annotations

from itertools import combinations

from scripts.form_progress._helpers.floats import is_answer, worked_float
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress._helpers.steps import is_float_answer, steps_of
from scripts.form_progress.constants import BOTH_ZEROS, ZERO_SIGN, ZERO_SIGN_INSIDE
from scripts.form_progress.main.zeros.zero_signs import zero_signs
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Answer, Row, Values


def is_flipped_zero(
    *, requirement: Requirement, row: Row, answer: Answer, names: frozenset[str]
) -> bool:
    """Only steps that can give both zeros, and that gave one here, are worked out again."""
    if not names or not is_float_answer(operand=requirement.asks, requirement=requirement):
        return False
    values: Values = values_of(requirement=requirement, row=row)
    right: WorkedFloat = worked_float(
        operand=requirement.asks, values=values, requirement=requirement
    )
    if right.errors or right.number is None:
        return False
    if is_answer(requirement=requirement, answer=answer, number=right.number):
        return False
    sites: tuple[Step, ...] = tuple(
        step
        for step in dict.fromkeys(steps_of(requirement.asks))
        if zero_signs(operand=step, requirement=requirement) == BOTH_ZEROS
    )
    for count in range(1, len(sites) + 1):
        for flipped in combinations(sites, count):
            other: WorkedFloat = worked_float(
                operand=requirement.asks,
                values=values,
                requirement=requirement,
                flipped=frozenset(flipped),
            )
            needed: str = ZERO_SIGN if right.number == other.number == 0 else ZERO_SIGN_INSIDE
            if (
                needed in names
                and not other.errors
                and is_answer(requirement=requirement, answer=answer, number=other.number)
            ):
                return True
    return False
