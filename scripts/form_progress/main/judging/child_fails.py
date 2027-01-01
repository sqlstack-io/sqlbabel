"""Whether a step fails for a large number, so that a safe step around it cannot give NULL."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import is_unheld, worked_out
from scripts.form_progress._helpers.steps import is_float_answer
from scripts.form_progress.constants import (
    ADD,
    BESIDE_NULL,
    ERROR,
    EXACT_STEPS,
    EXTREMES,
    NULL_OR_TOO_LARGE,
    ON_ZERO,
    OWN_WIDTH,
    PAST,
    STEPS,
    SUBTRACT,
)
from scripts.form_progress.main.judging.goes_unnoticed import goes_unnoticed
from scripts.form_progress.main.judging.has_room import has_room
from scripts.form_progress.main.judging.nulls_divisor import nulls_divisor
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand, Values
from scripts.form_requirements.models import DecimalType, WholeType


def child_fails(
    *, operand: Operand, values: Values, requirement: Requirement, target: str | None = None
) -> bool:
    """Whether it has to fail, on `target` or the source. Beside NULL that may go unnoticed.

    SQL that turns a zero divisor into NULL first works out both sides, in the source's width, so
    only a source that is marked may miss a failure there.
    """
    if not isinstance(operand, Step) or any(
        is_float_answer(operand=one, requirement=requirement) for one in operand.operands
    ):
        return False
    is_checked: bool = nulls_divisor(step=operand, requirement=requirement) and (
        target is not None or operand.hides != BESIDE_NULL
    )
    sides: list[tuple[Fraction | None, bool]] = [
        (
            worked_out(operand=one, values=values, requirement=requirement).number,
            child_fails(
                operand=one,
                values=values,
                requirement=requirement,
                target=OWN_WIDTH if is_checked and target else target,
            ),
        )
        for one in operand.operands
    ]
    if is_checked and any(fails for _, fails in sides):
        return True
    if any(number is None and not fails for number, fails in sides):
        return False
    if target is None and goes_unnoticed(step=operand, sides=sides, requirement=requirement):
        return False
    if any(fails for _, fails in sides):
        return True
    if (
        operand.settings.get(PAST, ERROR) != ERROR
        or operand.settings.get(STEPS, EXACT_STEPS) != EXACT_STEPS
        or operand.settings.get(ON_ZERO) == NULL_OR_TOO_LARGE
    ):
        return False
    numbers: list[Fraction | None] = [
        worked_out(operand=operand, values=values, requirement=requirement).number
    ]
    if operand.operation in (ADD, SUBTRACT, *EXTREMES):
        numbers += [number for number, _ in sides]
    return any(
        number is not None and not _is_held(step=operand, number=number, target=target)
        for number in numbers
    )


def _is_held(*, step: Step, number: Fraction, target: str | None) -> bool:
    """Decimals keep the source's room: a longer one gives its number elsewhere, never NULL."""
    if isinstance(step.result, WholeType):
        return has_room(target=target or "", kind=step.result, number=int(number))
    return not isinstance(step.result, DecimalType) or not is_unheld(
        answer=number, kind=step.result
    )
