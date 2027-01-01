"""The numbers of 39 digits that Snowflake's own sums and products keep."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import is_unheld, worked_out
from scripts.form_progress._helpers.steps import kind_of, steps_of
from scripts.form_progress.constants import HELD_128, HELD_128_LIMIT, SIGNED_128, STEPS
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Values
from scripts.form_requirements.models import DecimalType


def fits_128(*, number: Fraction, kind: DecimalType) -> bool:
    """Whether signed 128 bits of its last decimals hold it."""
    return -HELD_128_LIMIT <= number * 10**kind.scale < HELD_128_LIMIT


def is_lined_up(*, step: Step, requirement: Requirement) -> list[bool]:
    """Which sides are given more decimals before they are added."""
    decimals: int = step.result.scale if isinstance(step.result, DecimalType) else 0
    kinds: list[object] = [kind_of(operand=side, requirement=requirement) for side in step.operands]
    return [isinstance(kind, DecimalType) and kind.scale < decimals for kind in kinds]


def is_only_held(*, requirement: Requirement, values: Values) -> bool:
    """Whether every number past its digits is one that 128 bits hold, and there is one."""
    past: list[bool] = []
    for step in steps_of(requirement.asks):
        kind: object = step.result
        if not isinstance(kind, DecimalType):
            continue
        number: Fraction | None = worked_out(
            operand=step, values=values, requirement=requirement
        ).number
        if number is not None and is_unheld(answer=number, kind=kind):
            past.append(step.settings.get(STEPS) in (HELD_128, SIGNED_128) and fits_128(number=number, kind=kind))
    return bool(past) and all(past)
