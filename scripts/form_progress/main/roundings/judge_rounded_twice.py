"""A PostgreSQL divide rounded twice beside one rounded once."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress.constants import ROUND_QUOTIENT, ROUNDED_TWICE
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Row, Values


def judge_rounded_twice(
    *, requirement: Requirement, row: Row, pair: tuple[Answer, Answer], differences: list[str]
) -> bool | None:
    """Each number must be its own warehouse's, even where both are equal. `None` for others."""
    asked: object = requirement.asks
    if not isinstance(asked, Step) or asked.operation != ROUND_QUOTIENT:
        return False if ROUNDED_TWICE in differences else None
    if ROUNDED_TWICE not in differences:
        return False
    own, theirs = pair
    if not isinstance(own, str) or not isinstance(theirs, str):
        return None
    values: Values = values_of(requirement=requirement, row=row)
    twice, once = (
        worked_out(operand=asked, values=values, requirement=requirement, wraps=wraps).number
        for wraps in (True, False)
    )
    return Fraction(own) == twice and Fraction(theirs) == once
