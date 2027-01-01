"""Whether the 1 bits are asked of a number the source's type cannot hold."""

from __future__ import annotations

from scripts.form_progress._helpers.meaning import worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import COUNT_BITS
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Values


def counts_too_large(*, requirement: Requirement, values: Values, wraps: bool) -> bool:
    """Its count is of bits the number never had. With `wraps`, one that goes round fits."""
    return any(
        worked_out(
            operand=step.operands[0], values=values, requirement=requirement, wraps=wraps
        ).too_large
        for step in steps_of(requirement.asks)
        if step.operation == COUNT_BITS
    )
