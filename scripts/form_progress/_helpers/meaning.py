"""What a requirement's operation gives, worked out without any warehouse."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Operand, Row
from scripts.form_requirements._helpers.rounded import rounded
from scripts.form_requirements.models import DecimalType


def too_large_answer(*, requirement: Requirement, row: Row) -> Fraction | None:
    """The right answer when it has more digits than its type holds."""
    values: dict[str, str | None] = dict(zip(requirement.columns, row, strict=True))
    result: DecimalType | None = requirement.result
    answer: Fraction | None = _divide(
        operands=requirement.operands, result=result, values=values, requirement=requirement
    )
    if answer is None or result is None:
        return None
    return answer if abs(answer) >= 10 ** (result.precision - result.scale) else None


def _divide(
    *,
    operands: tuple[Operand, Operand],
    result: DecimalType | None,
    values: dict[str, str | None],
    requirement: Requirement,
) -> Fraction | None:
    left, right = (_value(operand=one, values=values, requirement=requirement) for one in operands)
    if left is None or not right or result is None:
        return None
    size: Fraction = rounded(
        value=abs(left / right), decimals=result.scale, rounding=requirement.rounding
    )
    return size if (left < 0) == (right < 0) else -size


def _value(
    *, operand: Operand, values: dict[str, str | None], requirement: Requirement
) -> Fraction | None:
    if isinstance(operand, tuple):
        return _divide(
            operands=operand, result=requirement.inner, values=values, requirement=requirement
        )
    text: str | None = values.get(operand, operand)
    return None if text is None else Fraction(text)
