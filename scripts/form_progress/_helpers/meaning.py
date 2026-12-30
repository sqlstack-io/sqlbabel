"""What a requirement's operation gives, worked out without any warehouse."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress.constants import (
    FEWEST_DECIMALS,
    LARGEST_GAP,
    MAX_PRECISION,
    MOST_DECIMALS,
)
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


def kept_elsewhere(requirement: Requirement) -> DecimalType | None:
    """What other warehouses keep of a divide whose values decide its decimals: 20 or what fits."""
    kinds: list[DecimalType | None] = [
        requirement.columns.get(operand, requirement.constant_type)
        for operand in requirement.operands
        if isinstance(operand, str)
    ]
    if requirement.result is not None or len(kinds) != len(requirement.operands):
        return None
    dividend, divisor = kinds
    if dividend is None or divisor is None:
        return None
    for scale in range(MOST_DECIMALS, FEWEST_DECIMALS - 1, -1):
        rounds_up: bool = dividend.scale > divisor.scale + scale
        precision: int = dividend.precision - dividend.scale + divisor.scale + rounds_up + scale
        if precision <= MAX_PRECISION:
            return DecimalType(precision, scale)
    return None


def is_quotient_cut(*, requirement: Requirement, row: Row, own: str, theirs: str) -> bool:
    """Whether `theirs` is the exact answer to the decimals kept, and `own` is as near as stated."""
    values: dict[str, str | None] = dict(zip(requirement.columns, row, strict=True))
    kept: DecimalType | None = kept_elsewhere(requirement)
    left, right = (
        _value(operand=one, values=values, requirement=requirement) for one in requirement.operands
    )
    if kept is None or left is None or not right:
        return False
    size: Fraction = abs(left / right)
    answer: Fraction = rounded(value=size, decimals=kept.scale, rounding=requirement.rounding)
    same_sign: bool = (left < 0) == (right < 0)
    gap: Fraction = abs(Fraction(own) - Fraction(theirs))
    return (
        Fraction(theirs) == (answer if same_sign else -answer)
        and gap <= LARGEST_GAP * size + LARGEST_GAP
    )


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
