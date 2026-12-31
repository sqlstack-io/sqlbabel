"""The input rows a greatest or a least must be answered on."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, constant_of
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements._helpers.floats import largest_float
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.models import DecimalType, FloatType
from scripts.form_requirements.types import NumberType


def extreme_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Equal numbers and the closest ones either side, small and as large as both types hold."""
    kinds: list[NumberType] = list(requirement.columns.values())
    if len(kinds) == 1:
        written: list[str] = [
            text
            for one in step.operands
            if column_of(operand=one, requirement=requirement) is None
            and (text := constant_of(one)) is not None
        ]
        rows: list[Row] = [
            (value,)
            for text in written
            for number in (Fraction(text), -Fraction(text))
            for value in _around(number=number, kind=kinds[0])
        ]
    else:
        rows = [
            (one, other)
            for number in _shared(kinds)
            for one in _around(number=number, kind=kinds[0])
            for other in _around(number=number, kind=kinds[1])
        ]
    return [row for row in dict.fromkeys(rows) if are_held(requirement=requirement, row=row)]


def _shared(kinds: list[NumberType]) -> list[Fraction]:
    """One, the largest number both types have exactly, and both below zero."""
    largest: Fraction = min(_largest(kind) for kind in kinds)
    unit: int = 10 ** min(_scale(kind) for kind in kinds)
    whole: Fraction = Fraction(math.floor(largest * unit), unit)
    return [sign * number for number in (Fraction(1), whole) for sign in (1, -1)]


def _scale(kind: NumberType) -> int:
    return kind.scale if isinstance(kind, DecimalType) else 0


def _largest(kind: NumberType) -> Fraction:
    if isinstance(kind, FloatType):
        return Fraction(largest_float(kind))
    if isinstance(kind, DecimalType):
        return Fraction(largest_steps(kind), 10**kind.scale)
    return Fraction(whole_limits(kind)[1])


def _around(*, number: Fraction, kind: NumberType) -> list[str]:
    """The type's own numbers next to `number`: the last at or below it, and one either side."""
    if isinstance(kind, FloatType):
        found: float = float(number)
        if kind.bits != 64:
            return [repr(found)]
        near: tuple[float, ...] = (
            math.nextafter(found, -math.inf),
            found,
            math.nextafter(found, math.inf),
        )
        return [repr(one) for one in near]
    steps: int = math.floor(number * 10 ** _scale(kind))
    return [
        decimal_text(steps=steps + more, kind=kind)
        if isinstance(kind, DecimalType)
        else str(steps + more)
        for more in (-1, 0, 1)
    ]
