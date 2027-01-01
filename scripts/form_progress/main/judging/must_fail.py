"""Whether a floating-point expression has to fail on a row."""

from __future__ import annotations

from dataclasses import replace

from scripts.form_progress._helpers.floats import worked_float
from scripts.form_progress._helpers.steps import is_float_answer, passes_failures_on, steps_of
from scripts.form_progress.constants import BESIDE_NULL_NOT_ZERO, DIVIDE_BY_ZERO, OUT_OF_RANGE
from scripts.form_progress.main.judging.child_fails import child_fails
from scripts.form_progress.main.judging.goes_unnoticed import goes_unnoticed
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Operand, Values


def must_fail(*, operand: Operand, values: Values, requirement: Requirement) -> bool:
    """Beside NULL a large number may go unnoticed, but in a safe step only where it is marked."""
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
    if passes_failures_on(operand) and all(
        side.errors <= {OUT_OF_RANGE, DIVIDE_BY_ZERO} for _, side in sides
    ):
        is_float_limit: bool = not operand.hides and not any(
            DIVIDE_BY_ZERO in side.errors
            or child_fails(operand=step, values=values, requirement=requirement)
            for one, side in sides
            for step in steps_of(one)
        )
        return not goes_unnoticed(
            step=replace(operand, hides=BESIDE_NULL_NOT_ZERO) if is_float_limit else operand,
            sides=[(side.number, bool(side.errors)) for _, side in sides],
            requirement=requirement,
        )
    has_null: bool = any(side.number is None and not side.errors for _, side in sides)
    return any(
        must_fail(operand=one, values=values, requirement=requirement)
        for one, side in sides
        if not (has_null and (operand.hides or side.errors == {OUT_OF_RANGE}))
    )
