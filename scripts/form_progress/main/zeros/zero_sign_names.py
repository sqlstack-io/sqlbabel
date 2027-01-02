"""The differences that BigQuery's lost sign of a zero makes, which a writer must name."""

from __future__ import annotations

from scripts.form_progress._helpers.steps import can_be_odd, constant_of, steps_of
from scripts.form_progress.constants import (
    AT_POLE,
    AT_ZERO,
    BIGQUERY,
    BOTH_ZEROS,
    COSECANT,
    FLOAT_DIVIDE,
    GAMMA,
    INFINITY,
    INFINITY_OR_NAN,
    ON_ZERO,
    POWER,
    ZERO_SIGN,
    ZERO_SIGN_INSIDE,
    ZERO_TO_NEGATIVE,
)
from scripts.form_progress.main.zeros.zero_signs import zero_signs
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand


def zero_sign_names(*, requirement: Requirement, target: str) -> frozenset[str]:
    """None where BigQuery works out both sides or neither."""
    if (requirement.warehouse == BIGQUERY) == (target == BIGQUERY):
        return frozenset()
    names: set[str] = set()
    if zero_signs(operand=requirement.asks, requirement=requirement) == BOTH_ZEROS:
        names.add(ZERO_SIGN)
    for step in steps_of(requirement.asks):
        for side in _shown_sides(step):
            if zero_signs(operand=side, requirement=requirement) == BOTH_ZEROS:
                names.add(ZERO_SIGN_INSIDE)
    return frozenset(names)


def _shown_sides(step: Step) -> tuple[Operand, ...]:
    """The sides whose zero gives an infinity with its own sign."""
    first, *others = step.operands
    if step.operation == FLOAT_DIVIDE and step.settings[ON_ZERO] == INFINITY_OR_NAN:
        return tuple(others)
    if step.operation == POWER and step.settings[ZERO_TO_NEGATIVE] == INFINITY:
        (exponent,) = others
        written: str | None = constant_of(exponent)
        is_below: bool = written is None or not _is_number(written) or float(written) < 0
        return (first,) if is_below and can_be_odd(exponent) else ()
    is_pole: bool = (step.operation == COSECANT and step.settings[AT_ZERO] == INFINITY) or (
        step.operation == GAMMA and step.settings[AT_POLE] == INFINITY_OR_NAN
    )
    return (first,) if is_pole else ()


def _is_number(written: str) -> bool:
    try:
        float(written)
    except ValueError:
        return False
    return True
