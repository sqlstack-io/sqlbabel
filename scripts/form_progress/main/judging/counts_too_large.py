"""Whether the 1 bits are asked of a number the source's type cannot hold."""

from __future__ import annotations

from scripts.form_progress._helpers.meaning import worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import COUNT_BITS
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Values


def counts_too_large(*, requirement: Requirement, values: Values) -> bool:
    """The source fails there, so a count is of bits that do not hold the number."""
    return any(
        worked_out(
            operand=step.operands[0], values=values, requirement=requirement, wraps=True
        ).too_large
        for step in steps_of(requirement.asks)
        if step.operation == COUNT_BITS
    )
