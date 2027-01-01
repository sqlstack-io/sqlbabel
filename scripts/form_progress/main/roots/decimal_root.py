"""The square root of a decimal: what its own warehouse gives, and what the others do."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import decimal_of
from scripts.form_progress.constants import (
    BELOW_ZERO,
    ERROR,
    KEEPS,
    NEGATIVE_ROOT,
    NINE_DECIMALS,
    NINE_IN_BINARY,
    POSTGRES,
    ROOT_DECIMALS,
)
from scripts.form_progress.main.roots.binary_root import binary_root
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements._helpers.quotients import postgres_root_decimals
from scripts.form_requirements.models import DecimalType


def is_decimal_root(
    *, requirement: Requirement, step: Step, row: Row, answer: Answer, warehouse: str
) -> bool:
    """Whether `answer` is what `warehouse` must give, to the last digit."""
    (operand,) = step.operands
    number: Fraction | None = worked_out(
        operand=operand, values=values_of(requirement=requirement, row=row), requirement=requirement
    ).number
    if number is None:
        return answer is None
    if number < 0:
        return answer == ({"error": NEGATIVE_ROOT} if step.settings[BELOW_ZERO] == ERROR else None)
    if not isinstance(answer, str):
        return False
    if warehouse == requirement.warehouse:
        kind: DecimalType = decimal_of(operand=operand, requirement=requirement)
        return Fraction(answer) == _own(step=step, number=number, kind=kind)
    if warehouse == POSTGRES:
        return Fraction(answer) == _rounded_root(number=number, decimals=ROOT_DECIMALS)
    return float(answer) == math.sqrt(float(number))


def _own(*, step: Step, number: Fraction, kind: DecimalType) -> Fraction:
    if step.settings[KEEPS] in (NINE_DECIMALS, NINE_IN_BINARY):
        unit: int = 10**ROOT_DECIMALS
        return Fraction(binary_root(int(number * unit)), unit)
    decimals: int = postgres_root_decimals(steps=int(number * 10**kind.scale), kind=kind)
    return _rounded_root(number=number, decimals=decimals)


def _rounded_root(*, number: Fraction, decimals: int) -> Fraction:
    """Halves cannot happen: the square of one has more decimals than `number`."""
    steps: int = int(number * 10 ** (2 * decimals))
    below: int = math.isqrt(steps)
    return Fraction(below + (steps - below * below > below), 10**decimals)
