"""Whether the exponent of a power can be odd, in floating point."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import written_float
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Operand


def can_be_odd(*, exponent: Operand, requirement: Requirement) -> bool:
    """Only one written in the query is known not to be. 3.00000000000000001 is 3 by then."""
    number: float | None = written_float(operand=exponent, requirement=requirement)
    return number is None or number % 2 == 1
