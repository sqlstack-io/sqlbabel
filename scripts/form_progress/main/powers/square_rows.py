"""The input rows a rounded square must be answered on."""

from __future__ import annotations

from itertools import product
from math import isqrt

from scripts.form_progress._helpers.steps import decimal_of
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements.main.roundings.rounding_steps import rounding_steps
from scripts.form_requirements.models import DecimalType


def square_rows(*, requirement: Requirement, square: Step, digits: int) -> list[Row]:
    """The column's values whose square is nearest to each point where the rounding changes."""
    kind: DecimalType = decimal_of(operand=square.operands[0], requirement=requirement)
    exact: DecimalType = DecimalType(2 * kind.precision, 2 * kind.scale)
    below: list[int] = [isqrt(abs(steps)) for steps in rounding_steps(kind=exact, digits=digits)]
    found: set[int] = {root + near for root, near in product(below, (0, 1))}
    return [
        (decimal_text(steps=sign * steps, kind=kind),)
        for steps, sign in product(sorted(found), (1, -1))
        if steps <= largest_steps(kind) and (steps or sign > 0)
    ]
