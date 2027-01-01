"""Whether the source may not notice that a number it divides is too large."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.steps import kind_of
from scripts.form_progress.constants import (
    BESIDE_NULL,
    NULL_ON_ZERO,
    ON_ZERO,
    REMAINDER,
    WHOLE_DIVIDE,
)
from scripts.form_progress.models import Requirement, Step
from scripts.form_requirements.models import WholeType


def goes_unnoticed(
    *, step: Step, sides: list[tuple[Fraction | None, bool]], requirement: Requirement
) -> bool:
    """Only in a marked step, beside a divisor that is NULL, or 0 that the step makes NULL."""
    if step.hides != BESIDE_NULL or step.operation not in (WHOLE_DIVIDE, REMAINDER):
        return False
    if step.settings[ON_ZERO] != NULL_ON_ZERO or not all(
        isinstance(kind_of(operand=side, requirement=requirement), WholeType)
        for side in step.operands
    ):
        return False
    (_, dividend_fails), (divisor, divisor_fails) = sides
    return dividend_fails and not divisor_fails and not divisor
