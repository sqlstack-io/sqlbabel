"""The operations inside an expression, the type of each part, and how ClickHouse does one."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress.constants import ADD, AS_DECIMAL, MULTIPLY, NEGATE
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand
from scripts.form_requirements.constants import SIGNED_128_LIMIT
from scripts.form_requirements.types import NumberType


def steps_of(operand: Operand) -> tuple[Step, ...]:
    """Every operation, the outer ones first."""
    if not isinstance(operand, Step):
        return ()
    found: list[Step] = [operand]
    for one in operand.operands:
        found += steps_of(one)
    return tuple(found)


def kind_of(*, operand: Operand, requirement: Requirement) -> NumberType | None:
    """`None` when the values decide it."""
    if not isinstance(operand, Step):
        return requirement.columns.get(operand, requirement.constant_type)
    if operand.operation == NEGATE:
        return kind_of(operand=operand.operands[0], requirement=requirement)
    return operand.result


def column_of(*, operand: Operand, requirement: Requirement) -> str | None:
    """The column an operand is, on its own or as a decimal."""
    if isinstance(operand, Step):
        if operand.operation != AS_DECIMAL:
            return None
        return column_of(operand=operand.operands[0], requirement=requirement)
    return operand if operand in requirement.columns else None


def signed_128(*, step: Step, numbers: list[Fraction], scales: list[int]) -> Fraction:
    """In signed 128 bits, lining up decimals and multiplying wrap round, but not adding."""
    left, right = numbers
    if step.operation == MULTIPLY:
        product: int = int(left * 10 ** scales[0]) * int(right * 10 ** scales[1])
        return Fraction(_wrapped(product), 10 ** sum(scales))
    unit: int = 10 ** max(scales)
    first, second = _wrapped(int(left * unit)), _wrapped(int(right * unit))
    total: int = first + second if step.operation == ADD else first - second
    if not -SIGNED_128_LIMIT <= total < SIGNED_128_LIMIT:
        raise OverflowError
    return Fraction(total, unit)


def _wrapped(number: int) -> int:
    return (number + SIGNED_128_LIMIT) % (2 * SIGNED_128_LIMIT) - SIGNED_128_LIMIT
