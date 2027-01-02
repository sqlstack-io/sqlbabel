"""The side of a floating-point calculation that brings its answer to a given number."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress.constants import ADD, MULTIPLY, SUBTRACT
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.floats import nearest_float
from scripts.form_requirements.models import DecimalType, FloatType
from scripts.form_requirements.types import NumberType


def side_that_gives(
    *, answer: Fraction, operator: str, other: str, is_second: bool, kind: NumberType
) -> str:
    """The number of `kind` nearest to the one that gives `answer` with `other` beside it."""
    exact: Fraction = _solved(
        answer=answer, operator=operator, other=Fraction(other), is_second=is_second
    )
    if isinstance(kind, FloatType):
        return repr(nearest_float(value=exact, kind=kind))
    if isinstance(kind, DecimalType):
        return decimal_text(steps=round(exact * 10**kind.scale), kind=kind)
    return str(round(exact))


def _solved(*, answer: Fraction, operator: str, other: Fraction, is_second: bool) -> Fraction:
    if operator == ADD:
        return answer - other
    if operator == SUBTRACT:
        return other - answer if is_second else answer + other
    if operator == MULTIPLY:
        return answer / other
    return other / answer if is_second else answer * other
