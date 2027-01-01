"""Whether a floating-point expression has to fail on a row."""

from __future__ import annotations

from dataclasses import replace

from scripts.form_progress._helpers.floats import worked_float
from scripts.form_progress._helpers.steps import is_float_answer, nulls_divisor, steps_of
from scripts.form_progress.constants import (
    BESIDE_NULL,
    FLOAT_DIVIDE,
    HIDDEN_LIMITS,
    MISSED_LARGE,
    OUT_OF_RANGE,
)
from scripts.form_progress.main.judging.child_fails import child_fails
from scripts.form_progress.main.judging.goes_unnoticed import goes_unnoticed
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Operand, Values


def must_fail(
    *,
    operand: Operand,
    values: Values,
    requirement: Requirement,
    excuses: frozenset[str] = frozenset(),
) -> bool:
    """Beside NULL it may go unnoticed, in a safe divide only where marked or `excuses` names it."""
    if not isinstance(operand, Step) or not is_float_answer(
        operand=operand, requirement=requirement
    ):
        return False
    if not worked_float(operand=operand, values=values, requirement=requirement).errors:
        return False
    sides: list[tuple[Operand, WorkedFloat]] = [
        (one, worked_float(operand=one, values=values, requirement=requirement))
        for one in operand.operands
        if is_float_answer(operand=one, requirement=requirement)
    ]
    if not any(side.errors for _, side in sides):
        return True
    if nulls_divisor(operand) and all(side.errors <= {OUT_OF_RANGE} for _, side in sides):
        is_limit: bool = all(
            _reaches_a_limit(side=one, values=values, requirement=requirement)
            for one, side in sides
            if side.errors
        )
        if is_limit and HIDDEN_LIMITS in excuses and _ends_as_null(step=operand, sides=sides):
            return False
        is_measured: bool = is_limit and MISSED_LARGE in excuses and not operand.hides
        return not goes_unnoticed(
            step=replace(operand, hides=BESIDE_NULL) if is_measured else operand,
            sides=[(side.number, bool(side.errors)) for _, side in sides],
            requirement=requirement,
        )
    has_null: bool = any(side.number is None and not side.errors for _, side in sides)
    return any(
        must_fail(operand=one, values=values, requirement=requirement, excuses=excuses)
        for one, side in sides
        if not (has_null and (operand.hides or side.errors == {OUT_OF_RANGE}))
    )


def _reaches_a_limit(*, side: Operand, values: Values, requirement: Requirement) -> bool:
    """Whether it fails only because floating point does not hold a number in it."""
    for step in steps_of(side):
        if child_fails(operand=step, values=values, requirement=requirement):
            return False
        worked: WorkedFloat = worked_float(operand=step, values=values, requirement=requirement)
        is_first: bool = bool(worked.errors) and not any(
            worked_float(operand=one, values=values, requirement=requirement).errors
            for one in step.operands
            if is_float_answer(operand=one, requirement=requirement)
        )
        if is_first and worked.number is None:
            return False
    return True


def _ends_as_null(*, step: Step, sides: list[tuple[Operand, WorkedFloat]]) -> bool:
    """Whether the divide is NULL elsewhere, where a side that fails is infinity or zero."""
    if step.operation != FLOAT_DIVIDE:
        return False
    (_, dividend), (_, divisor) = sides
    is_null_dividend: bool = dividend.number is None and not dividend.errors
    is_zero_divisor: bool = divisor.number == 0 or (divisor.number is None and not divisor.errors)
    return is_null_dividend or is_zero_divisor
