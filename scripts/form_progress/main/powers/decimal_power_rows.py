"""The input rows a whole power of a decimal must be answered on."""

from __future__ import annotations

from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, decimal_of
from scripts.form_progress.constants import EXPONENT
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements.models import DecimalType


def decimal_power_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Both sides of each power of ten, in the number and in its power, and halves beside them."""
    (operand,) = step.operands
    if len(requirement.columns) != 1 or column_of(operand=operand, requirement=requirement) is None:
        return []
    kind: DecimalType = decimal_of(operand=operand, requirement=requirement)
    exponent: int = step.settings[EXPONENT]
    largest: int = largest_steps(kind)
    places: set[int] = {10**digits for digits in range(kind.precision + 1)}
    places |= {
        _root(number=10**digits, exponent=exponent)
        for digits in range(exponent * kind.precision + 1)
    }
    found: set[int] = {place + near for place, near in product(places, (-5, -1, 0, 1, 2, 5))}
    found |= {place * 10 + 5 for place in places} | {largest, largest - 4, largest // 2, 0}
    rows: list[Row] = [
        (decimal_text(steps=sign * steps, kind=kind),)
        for steps, sign in product(sorted(found), (1, -1))
        if 0 <= steps <= largest and (steps or sign > 0)
    ]
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _root(*, number: int, exponent: int) -> int:
    """The largest whole number whose power is at most `number`."""
    low: int = 1
    high: int = number + 1
    while high - low > 1:
        middle: int = (low + high) // 2
        if middle**exponent <= number:
            low = middle
        else:
            high = middle
    return low
