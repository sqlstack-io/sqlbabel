"""Whether a step divides one whole number by another and turns a zero divisor into NULL."""

from __future__ import annotations

from scripts.form_progress._helpers.steps import kind_of
from scripts.form_progress.constants import NULL_ON_ZERO, ON_ZERO, REMAINDER, WHOLE_DIVIDE
from scripts.form_progress.models import Requirement, Step
from scripts.form_requirements.models import WholeType


def nulls_divisor(*, step: Step, requirement: Requirement) -> bool:
    """Decimals are not such a step: what their overflow does there is not measured yet."""
    return (
        step.operation in (WHOLE_DIVIDE, REMAINDER)
        and step.settings[ON_ZERO] == NULL_ON_ZERO
        and all(
            isinstance(kind_of(operand=side, requirement=requirement), WholeType)
            for side in step.operands
        )
    )
