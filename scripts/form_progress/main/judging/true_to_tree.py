"""A warehouse's own answer beside what its tree gives."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.floats import float_answer, is_answer
from scripts.form_progress._helpers.meaning import divides_by_zero, values_of, worked_out
from scripts.form_progress._helpers.steps import is_float_answer, steps_of
from scripts.form_progress.constants import (
    ANY_OTHER,
    BESIDE_ZERO,
    CAST_FLOAT,
    CAST_OF_NULL,
    CASTS,
    DECIMAL_POWER,
    DECIMAL_ROOT,
    FAILS,
    FAILURE_NAMES,
    MISSED_LARGE,
    NULL_PAST,
    NULL_STEPS,
    OUT_OF_RANGE,
    PAST,
    ROUND_QUOTIENT,
    SEEDED,
    SEEDED_FUNCTION,
    STEPS,
    WHOLE_DIGITS,
)
from scripts.form_progress.main.casts.cast_float_failure import cast_float_failure
from scripts.form_progress.main.casts.cast_of_null import is_cast_of_null
from scripts.form_progress.main.casts.cast_past import is_cast_past
from scripts.form_progress.main.casts.is_hidden_past import is_hidden_past
from scripts.form_progress.main.judging.child_fails import child_fails
from scripts.form_progress.main.judging.common_failure import common_failure
from scripts.form_progress.main.judging.counts_too_large import counts_too_large
from scripts.form_progress.main.judging.last_steps import last_steps
from scripts.form_progress.main.judging.must_fail import must_fail
from scripts.form_progress.main.judging.text_answer import text_answer
from scripts.form_progress.main.powers.is_decimal_power import is_decimal_power
from scripts.form_progress.main.roots.decimal_root import is_decimal_root
from scripts.form_progress.main.seeded.is_seeded_number import is_seeded_number
from scripts.form_progress.main.zeros.with_right_zero import with_right_zero
from scripts.form_progress.main.zeros.zero_sign_names import zero_sign_names
from scripts.form_progress.models import Allowance, Requirement, Step, Worked, WorkedFloat
from scripts.form_progress.types import Answer, Row, Values


def is_true_to_tree(
    *, requirement: Requirement, row: Row, own: Answer, rows: tuple[Row, ...] = ()
) -> bool:
    """Whether the warehouse's own answer is the required one, to the last bit but for a power."""
    if isinstance(requirement.asks, Step) and requirement.asks.operation == SEEDED:
        return is_seeded_number(function=requirement.asks.settings[SEEDED_FUNCTION], answer=own)
    values: Values = values_of(requirement=requirement, row=row)
    is_null_cast: bool = is_cast_of_null(requirement=requirement, values=values)
    if own == {"error": CAST_OF_NULL}:
        return is_null_cast
    if own == {"error": OUT_OF_RANGE} and is_hidden_past(requirement=requirement, values=values):
        return True
    if is_null_cast and not isinstance(own, dict):
        return False
    if isinstance(own, str) and is_cast_past(
        requirement=requirement, values=values, on_source=True
    ):
        return False
    if isinstance(requirement.asks, Step) and requirement.asks.operation == DECIMAL_ROOT:
        return is_decimal_root(
            requirement=requirement,
            step=requirement.asks,
            row=row,
            answer=own,
            warehouse=requirement.warehouse,
        )
    if isinstance(requirement.asks, Step) and requirement.asks.operation == DECIMAL_POWER:
        return is_decimal_power(
            requirement=requirement,
            step=requirement.asks,
            row=row,
            answer=own,
            warehouse=requirement.warehouse,
        )
    if isinstance(requirement.asks, Step) and requirement.asks.operation == WHOLE_DIGITS:
        return own == text_answer(
            requirement=requirement, step=requirement.asks, row=row, wraps=True
        )
    if not is_float_answer(operand=requirement.asks, requirement=requirement):
        return _is_exact_answer(requirement=requirement, row=row, own=own)
    worked: WorkedFloat = float_answer(requirement=requirement, row=row)
    if isinstance(own, dict):
        return own["error"] in worked.errors
    if own is None and must_fail(
        operand=requirement.asks,
        values=values,
        requirement=requirement,
        excuses=frozenset({MISSED_LARGE}),
    ):
        return False
    allowed: Allowance = last_steps(worked=worked, warehouse=requirement.warehouse)
    shown: Answer = with_right_zero(
        requirement=requirement,
        row=row,
        answer=own,
        names=zero_sign_names(requirement=requirement, target=ANY_OTHER),
        rows=rows,
    )
    return (own is None or not worked.errors) and is_answer(
        requirement=requirement, answer=shown, number=worked.number, allowed=allowed
    )


def _is_exact_answer(*, requirement: Requirement, row: Row, own: Answer) -> bool:
    """The same for a decimal or a whole number. Other failures are judged beside other answers."""
    values: Values = values_of(requirement=requirement, row=row)
    failure: str | None = common_failure(requirement=requirement, row=row) or cast_float_failure(
        operand=requirement.asks, values=values, requirement=requirement
    )
    if failure:
        return own == {"error": failure}
    if isinstance(own, dict):
        return _is_explained(requirement=requirement, row=row, error=own["error"])
    if (
        child_fails(operand=requirement.asks, values=values, requirement=requirement)
        if own is None
        else counts_too_large(requirement=requirement, values=values, wraps=True)
    ):
        return False
    try:
        worked: Worked = worked_out(
            operand=requirement.asks,
            values=values,
            requirement=requirement,
            wraps=True,
        )
    except OverflowError:
        return False
    steps: tuple[Step, ...] = steps_of(requirement.asks)
    if own is None or worked.number is not None or steps[0].operation == ROUND_QUOTIENT:
        return (None if own is None else Fraction(own)) == worked.number
    return any(
        step.result is None or (step.hides == BESIDE_ZERO and not Fraction(own)) for step in steps
    )


def _is_explained(*, requirement: Requirement, row: Row, error: str) -> bool:
    """Whether it may fail there. A step that is NULL past its type leaves that to the others."""
    steps: tuple[Step, ...] = steps_of(requirement.asks)
    is_safe: bool = any(
        step.settings.get(PAST) == NULL_PAST or step.settings.get(STEPS) == NULL_STEPS
        for step in steps
    )
    is_cast: bool = any(step.operation in (*CASTS, CAST_FLOAT) for step in steps)
    if (
        not is_safe
        and not is_cast
        and not any(step.settings.get(FAILS) in FAILURE_NAMES for step in steps)
    ):
        return True
    values: Values = values_of(requirement=requirement, row=row)
    if divides_by_zero(operand=requirement.asks, values=values, requirement=requirement):
        return True
    if not (is_safe or is_cast) or error != OUT_OF_RANGE:
        return False
    try:
        return worked_out(
            operand=requirement.asks, values=values, requirement=requirement, wraps=is_cast
        ).too_large
    except OverflowError:
        return True
