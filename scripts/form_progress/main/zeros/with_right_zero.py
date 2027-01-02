"""An answer of BigQuery's as it would be, had it not given a zero the other sign."""

from __future__ import annotations

from itertools import combinations

from scripts.form_progress._helpers.floats import is_answer, worked_float
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress._helpers.steps import is_float_answer, kind_of, steps_of
from scripts.form_progress.constants import ZERO_SIGN, ZERO_SIGN_INSIDE
from scripts.form_progress.main.zeros.has_other_sign import has_other_sign
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Answer, Row, Values
from scripts.form_requirements.models import WholeType


def with_right_zero(
    *,
    requirement: Requirement,
    row: Row,
    answer: Answer,
    names: frozenset[str],
    rows: tuple[Row, ...] = (),
) -> Answer:
    """`answer` itself, unless a sign that one of `rows` can give, or `row` negated, explains it."""
    if not names or not is_float_answer(operand=requirement.asks, requirement=requirement):
        return answer
    values: Values = values_of(requirement=requirement, row=row)
    right: WorkedFloat = worked_float(
        operand=requirement.asks, values=values, requirement=requirement
    )
    if right.number is None or is_answer(
        requirement=requirement, answer=answer, number=right.number
    ):
        return answer
    sites: tuple[Step, ...] = tuple(
        step
        for step in dict.fromkeys(steps_of(requirement.asks))
        if has_other_sign(step=step, requirement=requirement, row=row, rows=rows)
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
                and other.number is not None
                and other.errors <= right.errors
                and is_answer(requirement=requirement, answer=answer, number=other.number)
            ):
                is_whole: bool = isinstance(
                    kind_of(operand=requirement.asks, requirement=requirement), WholeType
                )
                return str(int(right.number)) if is_whole else repr(right.number)
    return answer
