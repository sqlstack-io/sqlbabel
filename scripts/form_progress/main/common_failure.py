"""Where ClickHouse's gcd and lcm fail although there is an answer."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import right_answer, values_of, worked_out
from scripts.form_progress._helpers.steps import kind_of, steps_of
from scripts.form_progress.constants import (
    DIVIDE_BY_ZERO,
    FAILS,
    FEWEST_LIMITED_BITS,
    OUT_OF_RANGE,
    ZERO_AND_LIMITS,
)
from scripts.form_progress.models import Requirement, Step, Worked
from scripts.form_progress.types import Answer, Row, Values
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.models import WholeType


def common_failure(*, requirement: Requirement, row: Row) -> str | None:
    """The error of the first one that fails there, by the rule measured on every pair of types."""
    values: Values = values_of(requirement=requirement, row=row)
    for step in reversed(steps_of(requirement.asks)):
        if step.settings.get(FAILS) != ZERO_AND_LIMITS:
            continue
        numbers: list[Fraction | None] = [
            worked_out(operand=one, values=values, requirement=requirement, wraps=True).number
            for one in step.operands
        ]
        error: str | None = _failure(step=step, numbers=numbers, requirement=requirement)
        if error:
            return error
    return None


def is_answered(*, requirement: Requirement, row: Row, theirs: Answer) -> bool:
    """Whether another warehouse gives the right number there, or fails because it has no room."""
    right: Worked = right_answer(requirement=requirement, row=row)
    if theirs == {"error": OUT_OF_RANGE}:
        return right.too_large
    return isinstance(theirs, str) and Fraction(theirs) == right.number


def _failure(*, step: Step, numbers: list[Fraction | None], requirement: Requirement) -> str | None:
    if None in numbers:
        return None
    if 0 in numbers:
        return DIVIDE_BY_ZERO
    kinds: list[WholeType] = [
        kind
        for one in step.operands
        if isinstance(kind := kind_of(operand=one, requirement=requirement), WholeType)
    ]
    smallest: list[bool] = [
        number == whole_limits(kind)[0] for kind, number in zip(kinds, numbers, strict=True)
    ]
    if all(kind.signed for kind in kinds) and (
        (smallest[0] and numbers[1] == -1) or (smallest[1] and numbers[0] == -1)
    ):
        return OUT_OF_RANGE
    is_limited: bool = (
        isinstance(step.result, WholeType)
        and step.result.signed
        and step.result.bits >= FEWEST_LIMITED_BITS
    )
    if is_limited and isinstance(step.result, WholeType):
        limits: tuple[int, int] = whole_limits(step.result)
        if any(number in limits for number in numbers):
            return OUT_OF_RANGE
    return None
