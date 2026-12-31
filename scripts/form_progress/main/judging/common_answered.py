"""Whether another warehouse has the answer where ClickHouse's gcd or lcm fails."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import right_answer
from scripts.form_progress.constants import OUT_OF_RANGE
from scripts.form_progress.models import Requirement, Worked
from scripts.form_progress.types import Answer, Row


def is_common_answered(*, requirement: Requirement, row: Row, theirs: Answer) -> bool:
    """Whether another warehouse gives the right number there, or fails because it has no room."""
    right: Worked = right_answer(requirement=requirement, row=row)
    if theirs == {"error": OUT_OF_RANGE}:
        return right.too_large
    return isinstance(theirs, str) and Fraction(theirs) == right.number
