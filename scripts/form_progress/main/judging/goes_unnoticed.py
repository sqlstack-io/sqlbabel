"""Whether the source may not notice that a number it divides is too large."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress.constants import BESIDE_NULL
from scripts.form_progress.main.judging.nulls_divisor import nulls_divisor
from scripts.form_progress.models import Requirement, Step


def goes_unnoticed(
    *, step: Step, sides: list[tuple[Fraction | None, bool]], requirement: Requirement
) -> bool:
    """Only in a marked step, beside a divisor that is NULL, or 0 that the step makes NULL."""
    if step.hides != BESIDE_NULL or not nulls_divisor(step=step, requirement=requirement):
        return False
    (_, dividend_fails), (divisor, divisor_fails) = sides
    return dividend_fails and not divisor_fails and not divisor
