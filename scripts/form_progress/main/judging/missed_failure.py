"""Which failure the source may have answered without noticing."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.floats import is_over_zero_at, number_of, worked_float
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress._helpers.steps import (
    kind_of,
    passes_failures_on,
    steps_of,
)
from scripts.form_progress.constants import (
    BESIDE_ZERO,
    DIVIDE_BY_ZERO,
    DIVIDES,
    FLOAT_DIVIDES,
    MISSED_LARGE,
    MISSED_ROOT,
    MISSED_ZERO,
    NEGATIVE_ROOT,
    OUT_OF_RANGE,
    TRUTHS,
)
from scripts.form_progress.main.judging.child_fails import child_fails
from scripts.form_progress.main.judging.goes_unnoticed import goes_unnoticed
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Answer, Row, Values
from scripts.form_requirements.models import FloatType


def missed_failure(
    *, requirement: Requirement, row: Row, pair: tuple[Answer, Answer]
) -> str | None:
    """The difference that explains the source's NULL, or marked 0, where the other one failed."""
    own, theirs = pair
    if isinstance(own, dict) or own in TRUTHS or (own is not None and float(own)):
        return None
    values: Values = values_of(requirement=requirement, row=row)
    marked: list[Step] = [step for step in steps_of(requirement.asks) if step.hides]
    if theirs == {"error": NEGATIVE_ROOT}:
        is_missed: bool = own is None and any(
            _hides_a_root(step=step, values=values, requirement=requirement) for step in marked
        )
        return MISSED_ROOT if is_missed else None
    if theirs == {"error": OUT_OF_RANGE}:
        for step in marked:
            sides: list[tuple[Fraction | float | None, bool]] = [
                (
                    number_of(operand=side, values=values, requirement=requirement),
                    child_fails(operand=side, values=values, requirement=requirement),
                )
                for side in step.operands
            ]
            if own is None and goes_unnoticed(step=step, sides=sides, requirement=requirement):
                return MISSED_LARGE
        return None
    if theirs != {"error": DIVIDE_BY_ZERO}:
        return None
    inside: list[Step] = []
    for step in marked:
        if passes_failures_on(step) and step.hides != BESIDE_ZERO:
            if own is None and _hides_a_zero(step=step, values=values, requirement=requirement):
                return MISSED_ZERO
        elif step.hides == BESIDE_ZERO or own is None:
            inside += steps_of(step)[1:]
    divides: list[Step] = [step for step in inside if step.operation in (*DIVIDES, *FLOAT_DIVIDES)]
    is_over_zero: bool = any(
        is_over_zero_at(step=step, values=values, requirement=requirement) for step in divides
    )
    return MISSED_ZERO if is_over_zero else None


def _hides_a_root(*, step: Step, values: Values, requirement: Requirement) -> bool:
    """Whether one side has a root that fails there, where the step may not notice it."""
    sides: list[WorkedFloat] = [
        worked_float(operand=side, values=values, requirement=requirement)
        for side in step.operands
        if isinstance(kind_of(operand=side, requirement=requirement), FloatType)
    ]
    if passes_failures_on(step) and step.hides != BESIDE_ZERO:
        if len(sides) != len(step.operands):
            return False
        return goes_unnoticed(
            step=step,
            sides=[(side.number, NEGATIVE_ROOT in side.errors) for side in sides],
            requirement=requirement,
        )
    has_null: bool = any(side.number is None and not side.errors for side in sides)
    return has_null and any(NEGATIVE_ROOT in side.errors for side in sides)


def _hides_a_zero(*, step: Step, values: Values, requirement: Requirement) -> bool:
    """Whether one side divides by zero where the function that divides them may not notice."""
    sides: list[tuple[Fraction | float | None, bool]] = []
    for side in step.operands:
        divides: list[Step] = [
            one for one in steps_of(side) if one.operation in (*DIVIDES, *FLOAT_DIVIDES)
        ]
        is_over_zero: bool = any(
            is_over_zero_at(step=one, values=values, requirement=requirement) for one in divides
        )
        sides.append(
            (number_of(operand=side, values=values, requirement=requirement), is_over_zero)
        )
    return goes_unnoticed(step=step, sides=sides, requirement=requirement)
