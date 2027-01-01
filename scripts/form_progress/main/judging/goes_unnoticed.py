"""Whether the source may not notice that a number it divides, or divides by, is too large."""

from __future__ import annotations

from collections.abc import Sequence
from fractions import Fraction

from scripts.form_progress._helpers.steps import divides_wholes, nulls_divisor
from scripts.form_progress.constants import BESIDE_NULL, MISSED_DIVIDEND, MISSED_DIVISOR
from scripts.form_progress.models import Requirement, Step


def goes_unnoticed(
    *, step: Step, sides: Sequence[tuple[Fraction | float | None, bool]], requirement: Requirement
) -> bool:
    """Only in a marked step, beside NULL, or a divisor of 0 that the step makes NULL."""
    if not step.hides or not nulls_divisor(step):
        return False
    (dividend, dividend_fails), (divisor, divisor_fails) = sides
    misses_dividend: bool = dividend_fails and not divisor_fails and not divisor
    if divides_wholes(step=step, requirement=requirement):
        return misses_dividend and step.hides == BESIDE_NULL
    misses_divisor: bool = divisor_fails and not dividend_fails and dividend is None
    return (
        misses_dividend and step.operation in MISSED_DIVIDEND.get(requirement.warehouse, ())
    ) or (misses_divisor and step.operation in MISSED_DIVISOR.get(requirement.warehouse, ()))
