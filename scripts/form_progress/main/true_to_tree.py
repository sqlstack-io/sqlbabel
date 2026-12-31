"""A warehouse's own floating-point answer beside what its tree gives."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import float_answer, is_answer
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress.constants import POWER_LIMITS
from scripts.form_progress.main.must_fail import must_fail
from scripts.form_progress.main.power_steps import power_steps
from scripts.form_progress.models import Requirement, WorkedFloat
from scripts.form_progress.types import Answer, Row


def is_true_to_tree(*, requirement: Requirement, row: Row, own: Answer) -> bool:
    """Whether the warehouse's own answer is the required one, to the last bit but for a power."""
    worked: WorkedFloat = float_answer(requirement=requirement, row=row)
    if isinstance(own, dict):
        return own["error"] in worked.errors
    if own is None and must_fail(
        operand=requirement.asks,
        values=values_of(requirement=requirement, row=row),
        requirement=requirement,
    ):
        return False
    usual, near_one = POWER_LIMITS[requirement.warehouse]
    steps: int = (
        0 if worked.base is None else power_steps(base=worked.base, usual=usual, near_one=near_one)
    )
    return (own is None or not worked.errors) and is_answer(
        requirement=requirement, answer=own, number=worked.number, steps=steps
    )
