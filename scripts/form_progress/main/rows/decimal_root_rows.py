"""The input rows the square root of a decimal must be answered on."""

from __future__ import annotations

from fractions import Fraction
from math import isqrt

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, decimal_of
from scripts.form_progress.constants import HARD_ROOTS, MOST_ROOT_GROUPS
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements.models import DecimalType


def decimal_root_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Both sides of each group of 4 digits, numbers beside a tie, and whole roots."""
    (operand,) = step.operands
    if len(requirement.columns) != 1 or column_of(operand=operand, requirement=requirement) is None:
        return []
    kind: DecimalType = decimal_of(operand=operand, requirement=requirement)
    unit: Fraction = Fraction(1, 10**kind.scale)
    whole: int = isqrt(largest_steps(kind) // 10**kind.scale)
    places: list[Fraction] = [
        Fraction(10000) ** power for power in range(-MOST_ROOT_GROUPS, MOST_ROOT_GROUPS + 1)
    ]
    places += [Fraction(4), Fraction(whole * whole)]
    found: list[Fraction] = [Fraction(hard) for hard in HARD_ROOTS]
    for near in (-1, 0, 1):
        found += [place + near * unit for place in places]
    rows: list[Row] = [
        (decimal_text(steps=int(number / unit), kind=kind),)
        for number in found
        if number >= 0 and number % unit == 0
    ]
    return [row for row in rows if are_held(requirement=requirement, row=row)]
