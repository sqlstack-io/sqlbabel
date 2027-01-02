"""Whether a step fails for a large number, so that a safe step around it cannot give NULL."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import is_past_128, is_unheld, worked_out
from scripts.form_progress._helpers.steps import (
    answers_on_zero,
    divides_wholes,
    is_float_answer,
    steps_of,
)
from scripts.form_progress.constants import (
    ADD,
    ANSWERS_TOO_LARGE,
    CAST_FLOAT,
    CAST_WHOLE,
    ERROR,
    EXACT_STEPS,
    EXTREMES,
    FAILS,
    HELD_128,
    NULL_ON_SMALLEST,
    NULL_OR_TOO_LARGE,
    NULL_PAST,
    NULL_STEPS,
    ON_ZERO,
    OWN_WIDTH,
    PAST,
    STEPS,
    SUBTRACT,
)
from scripts.form_progress.main.casts.cast_float_failure import cast_float_failure
from scripts.form_progress.main.judging.goes_unnoticed import goes_unnoticed
from scripts.form_progress.main.judging.has_room import has_room
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand, Values
from scripts.form_requirements._helpers.wholes import holds
from scripts.form_requirements.models import DecimalType, WholeType


def child_fails(
    *, operand: Operand, values: Values, requirement: Requirement, target: str | None = None
) -> bool:
    """Whether it must fail, on `target` or the source. Only a marked source misses it by NULL."""
    if isinstance(operand, Step) and operand.operation == CAST_FLOAT:
        return bool(cast_float_failure(operand=operand, values=values, requirement=requirement))
    if not isinstance(operand, Step) or any(
        is_float_answer(operand=one, requirement=requirement) for one in operand.operands
    ):
        return False
    is_divide: bool = answers_on_zero(operand)
    sides: list[tuple[Fraction | None, bool]] = [
        (
            worked_out(operand=one, values=values, requirement=requirement).number,
            child_fails(
                operand=one,
                values=values,
                requirement=requirement,
                target=OWN_WIDTH if is_divide and target else target,
            ),
        )
        for one in operand.operands
    ]
    is_missed: bool = target is None and goes_unnoticed(
        step=operand, sides=sides, requirement=requirement
    )
    is_loose: bool = (
        target is None
        and operand.hides is not None
        and is_divide
        and divides_wholes(step=operand, requirement=requirement)
    )
    if is_divide and not is_missed and not is_loose and any(fails for _, fails in sides):
        return True
    nulls: list[Operand] = [
        one
        for one, (number, fails) in zip(operand.operands, sides, strict=True)
        if number is None and not fails
    ]
    if nulls:
        return (
            target is not None
            and any(fails for _, fails in sides)
            and all(
                _is_caught(operand=one, values=values, requirement=requirement) for one in nulls
            )
        )
    if is_missed:
        return False
    if any(fails for _, fails in sides):
        return True
    if (
        operand.settings.get(PAST, ERROR) != ERROR
        or operand.settings.get(STEPS, EXACT_STEPS) not in (EXACT_STEPS, HELD_128)
        or operand.settings.get(ON_ZERO) in ANSWERS_TOO_LARGE
    ):
        return False
    if operand.settings.get(STEPS) == HELD_128:
        return is_past_128(step=operand, sides=sides, values=values, requirement=requirement)
    numbers: list[Fraction | None] = [
        worked_out(operand=operand, values=values, requirement=requirement).number
    ]
    if operand.operation in (ADD, SUBTRACT, *EXTREMES):
        numbers += [number for number, _ in sides]
    return any(
        number is not None and not _is_held(step=operand, number=number, target=target)
        for number in numbers
    )


def _is_caught(*, operand: Operand, values: Values, requirement: Requirement) -> bool:
    """Whether a safe step in it made the NULL, which hides no failure of the side beside it."""
    for step in steps_of(operand):
        is_safe: bool = (
            step.settings.get(PAST) == NULL_PAST
            or step.settings.get(STEPS) == NULL_STEPS
            or step.settings.get(ON_ZERO) == NULL_OR_TOO_LARGE
            or step.settings.get(FAILS) == NULL_ON_SMALLEST
        )
        answer, *numbers = [
            worked_out(operand=one, values=values, requirement=requirement).number
            for one in (step, *step.operands)
        ]
        if is_safe and answer is None and None not in numbers:
            return True
    return False


def _is_held(*, step: Step, number: Fraction, target: str | None) -> bool:
    """Decimals keep the source's room: a longer one gives its number elsewhere, never NULL."""
    if step.operation == CAST_WHOLE and isinstance(step.result, WholeType):
        return holds(kind=step.result, number=int(number))
    if isinstance(step.result, WholeType):
        return has_room(target=target or "", kind=step.result, number=int(number))
    return not isinstance(step.result, DecimalType) or not is_unheld(
        answer=number, kind=step.result
    )
