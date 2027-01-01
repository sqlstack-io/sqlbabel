"""Two answers to a row where a cast to a whole number cannot give one."""

from __future__ import annotations

from scripts.form_progress._helpers.meaning import divides_by_zero, values_of
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import (
    CAST_NULL,
    CAST_OF_NULL,
    CAST_WHOLE,
    OUT_OF_RANGE,
    WRAPPED,
)
from scripts.form_progress.main.casts.cast_of_null import is_cast_of_null
from scripts.form_progress.main.casts.cast_past import is_cast_past
from scripts.form_progress.main.casts.is_hidden_past import is_hidden_past
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer, Row, Values


def judge_cast_row(
    *, requirement: Requirement, row: Row, pair: tuple[Answer, Answer], differences: list[str]
) -> bool | None:
    """`None` where the casts settle nothing. Past the type, a number must be the same one."""
    own, theirs = pair
    of_null: Answer = {"error": CAST_OF_NULL}
    if not any(step.operation == CAST_WHOLE for step in steps_of(requirement.asks)):
        return False if of_null in pair else None
    values: Values = values_of(requirement=requirement, row=row)
    is_past: bool = is_cast_past(requirement=requirement, values=values, on_source=False)
    if of_null in pair:
        return (
            CAST_NULL in differences
            and own == of_null
            and theirs is None
            and not is_past
            and is_cast_of_null(requirement=requirement, values=values)
            and not divides_by_zero(
                operand=requirement.asks, values=values, requirement=requirement
            )
        )
    if {own is None, theirs is None} == {True, False} and is_hidden_past(
        requirement=requirement, values=values
    ):
        is_hidden: bool = own == {"error": OUT_OF_RANGE} and CAST_NULL in differences
        return is_hidden and not is_past
    if not is_past or isinstance(own, dict):
        return False if is_past and isinstance(theirs, str) else None
    if isinstance(theirs, str):
        return None if own == theirs else False
    is_named: bool = WRAPPED in differences and theirs == {"error": OUT_OF_RANGE}
    return (is_named and is_true_to_tree(requirement=requirement, row=row, own=own)) or None
