"""How each warehouse gives an answer that floating point does not hold."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import float_answer
from scripts.form_progress.constants import FAILS_PAST
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Answer, Operand, Row


def is_own_overflow(*, requirement: Requirement, row: Row, answer: Answer, warehouse: str) -> bool:
    """Whether `warehouse` fails, or gives infinity or zero, for an answer past the limits."""
    asked: Operand = requirement.asks
    if not isinstance(asked, Step) or asked.operation not in FAILS_PAST:
        return True
    worked: WorkedFloat = float_answer(requirement=requirement, row=row)
    if not worked.past or answer is None:
        return True
    if warehouse in FAILS_PAST[asked.operation]:
        return isinstance(answer, dict) or float(answer) != worked.number
    return not isinstance(answer, dict)
