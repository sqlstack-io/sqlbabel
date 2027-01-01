"""How each warehouse gives an answer that floating point does not hold."""

from __future__ import annotations

from dataclasses import replace

from scripts.form_progress._helpers.floats import float_answer
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress.constants import (
    FLOAT_DIVIDE,
    FLOAT_OPERATIONS,
    FLOAT_REMAINDER,
    INFINITY_OR_NAN,
    INFINITY_OR_ZERO,
    LIST_ANSWERS,
    MATHS_LIMITS,
    MISSED_LARGE,
    NEVER_FAILS_PAST,
    NULL_OR_ZERO,
    ON_ZERO,
    OUT_OF_RANGE,
    OWN_FREE_DIVIDE,
    OWN_LIMITS,
    PAST,
    POWER,
    SAFE_EVERYWHERE,
    SAFE_ON_ZERO,
    SAFE_STEPS_ON,
)
from scripts.form_progress.main.judging.must_fail import must_fail
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Operand, Row, Values


def is_own_overflow(
    *,
    requirement: Requirement,
    row: Row,
    answer: Answer,
    warehouse: str,
    differences: frozenset[str],
) -> bool:
    """Whether `warehouse` fails, or gives infinity or zero, where a step is past the limits."""
    freely, worked = (
        float_answer(
            requirement=replace(
                requirement, asks=_limited(operand=requirement.asks, warehouse=limits)
            ),
            row=row,
            differences=differences,
        )
        for limits in (None, warehouse)
    )
    if OUT_OF_RANGE in freely.errors or not freely.past:
        return True
    if answer is None:
        own: Requirement = replace(
            requirement,
            warehouse=warehouse,
            asks=_limited(operand=requirement.asks, warehouse=warehouse),
        )
        values: Values = values_of(requirement=requirement, row=row)
        always, noticed = (
            must_fail(operand=own.asks, values=values, requirement=own, excuses=excuses)
            for excuses in (frozenset[str](), frozenset({MISSED_LARGE}))
        )
        return OUT_OF_RANGE not in worked.errors or (always and not noticed)
    if isinstance(answer, dict):
        return answer["error"] in worked.errors
    stops_early: bool = worked.steps_past is not None and float(answer) != worked.number
    return OUT_OF_RANGE not in worked.errors or stops_early


def _limited(*, operand: Operand, warehouse: str | None) -> Operand:
    """`operand` with the limits of `warehouse` on every step, or with none that fails."""
    if not isinstance(operand, Step):
        return operand
    settings: dict[str, object] = dict(operand.settings)
    is_float: bool = operand.operation in (
        *FLOAT_OPERATIONS,
        FLOAT_REMAINDER,
        POWER,
        *LIST_ANSWERS,
        *MATHS_LIMITS,
    )
    if is_float:
        settings[PAST] = _own_limits(step=operand, warehouse=warehouse)
    operands: tuple[Operand, ...] = tuple(
        _limited(operand=one, warehouse=warehouse) for one in operand.operands
    )
    return replace(operand, operands=operands, settings=settings)


def _own_limits(*, step: Step, warehouse: str | None) -> str:
    """What was measured. PostgreSQL's plain steps fail, and BigQuery's `IEEE_DIVIDE` never does."""
    if warehouse is None or step.operation in NEVER_FAILS_PAST.get(warehouse, ()):
        return INFINITY_OR_ZERO
    is_safe: bool = warehouse in SAFE_STEPS_ON or step.operation in SAFE_EVERYWHERE
    if step.settings[PAST] == NULL_OR_ZERO and is_safe:
        return NULL_OR_ZERO
    is_free: bool = step.operation == FLOAT_DIVIDE and (
        step.settings[ON_ZERO] == INFINITY_OR_NAN
        or (step.settings[ON_ZERO] in SAFE_ON_ZERO and step.settings[PAST] == INFINITY_OR_ZERO)
    )
    if is_free and warehouse in OWN_FREE_DIVIDE:
        return INFINITY_OR_ZERO
    return OWN_LIMITS.get(warehouse, INFINITY_OR_ZERO)
