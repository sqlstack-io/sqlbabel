"""Whether the source may not notice that a number it divides, or divides by, is too large."""

from __future__ import annotations

from collections.abc import Sequence
from fractions import Fraction

from scripts.form_progress._helpers.steps import (
    answers_on_zero,
    divides_wholes,
    passes_failures_on,
)
from scripts.form_progress.constants import (
    BESIDE_NULL,
    BESIDE_NULL_NOT_ZERO,
    MISSED_DIVIDEND,
    MISSED_DIVISOR,
    ON_ZERO,
    POWER,
    ZERO_EVEN_FOR_NULL,
)
from scripts.form_progress.models import Requirement, Step


def goes_unnoticed(
    *, step: Step, sides: Sequence[tuple[Fraction | float | None, bool]], requirement: Requirement
) -> bool:
    """Only in a marked step, beside NULL, or beside a divisor of 0 where the mark says so."""
    if not step.hides or not passes_failures_on(step):
        return False
    (dividend, dividend_fails), (divisor, divisor_fails) = sides
    if step.hides == BESIDE_NULL_NOT_ZERO:
        if not dividend_fails:
            return divisor_fails and dividend is None
        shows_dividend: bool = (
            step.operation == POWER or step.settings[ON_ZERO] == ZERO_EVEN_FOR_NULL
        )
        return not divisor_fails and divisor is None and not shows_dividend
    if not answers_on_zero(step):
        return False
    misses_dividend: bool = dividend_fails and not divisor_fails and not divisor
    if divides_wholes(step=step, requirement=requirement):
        return misses_dividend and step.hides == BESIDE_NULL
    misses_divisor: bool = divisor_fails and not dividend_fails and dividend is None
    return (
        misses_dividend and step.operation in MISSED_DIVIDEND.get(requirement.warehouse, ())
    ) or (misses_divisor and step.operation in MISSED_DIVISOR.get(requirement.warehouse, ()))
