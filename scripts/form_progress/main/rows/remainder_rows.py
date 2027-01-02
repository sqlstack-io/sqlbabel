"""The input rows a remainder of floating-point numbers must be answered on."""

from __future__ import annotations

import math
from fractions import Fraction
from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, constant_of
from scripts.form_progress.constants import HARD_REMAINDERS, WHOLE_FROM
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.floats import float_of
from scripts.form_requirements.models import DecimalType, FloatType
from scripts.form_requirements.types import NumberType


def remainder_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Where the two rules differ, where a step is past the limits, and both sides of a multiple."""
    names: list[str] = list(requirement.columns)
    sides: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in step.operands
    ]
    if sides == names:
        pairs: product[tuple[tuple[float, float], int]] = product(HARD_REMAINDERS, (1, -1))
        first, second = requirement.columns.values()
        rows: list[Row] = [
            (_nearest(number=sign * left, kind=first), _nearest(number=right, kind=second))
            for (left, right), sign in pairs
        ]
        return [row for row in rows if are_held(requirement=requirement, row=row)]
    written: str | None = constant_of(step.operands[1])
    if sides != [*names, None] or written is None or not float(written):
        return []
    values: list[float] = []
    for count in (1, 2, 3, 7, 1001, *WHOLE_FROM):
        multiple: float = abs(float(written)) * count
        values += [math.nextafter(multiple, 0), multiple, math.nextafter(multiple, math.inf)]
    finite: list[float] = [value for value in values if math.isfinite(value)]
    return [(repr(sign * value),) for value, sign in product(finite, (1, -1))]


def _nearest(*, number: float, kind: NumberType) -> str:
    """The column's own number closest to this one, which a decimal or a whole one may not hold."""
    if isinstance(kind, FloatType):
        return repr(float_of(text=repr(number), kind=kind))
    if isinstance(kind, DecimalType):
        return decimal_text(steps=round(Fraction(number) * 10**kind.scale), kind=kind)
    return str(round(number))
