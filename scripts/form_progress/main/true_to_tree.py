"""A warehouse's own floating-point answer beside what its tree gives."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import float_answer, is_answer
from scripts.form_progress.models import Requirement, WorkedFloat
from scripts.form_progress.types import Answer, Row


def is_true_to_tree(*, requirement: Requirement, row: Row, own: Answer) -> bool:
    """Whether the warehouse's own answer is what the required operations give, to the last bit."""
    worked: WorkedFloat = float_answer(requirement=requirement, row=row)
    if isinstance(own, dict):
        return own["error"] in worked.errors
    return (own is None or not worked.errors) and is_answer(
        requirement=requirement, answer=own, number=worked.number
    )
