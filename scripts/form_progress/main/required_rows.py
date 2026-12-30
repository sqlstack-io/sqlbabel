"""The input rows a requirement must be answered on."""

from __future__ import annotations

from scripts.form_progress._helpers.operation_rows import (
    divide_rows,
    nearest_values,
    rows_beside_a_constant,
    rows_between_columns,
)
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import ADD, DIVIDE, MULTIPLY, SUBTRACT
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements.main.decimal_extremes import decimal_extremes
from scripts.form_requirements.main.near_zero_values import near_zero_values


def required_rows(requirement: Requirement) -> tuple[Row, ...]:
    """One value for each column, in the columns' order. Nobody writes these down by hand."""
    steps: tuple[Step, ...] = steps_of(requirement.asks)
    rows: list[Row] = (
        _one_column(requirement=requirement, steps=steps)
        if len(requirement.columns) == 1
        else _two_columns(requirement=requirement, steps=steps)
    )
    return tuple(dict.fromkeys(rows))


def _one_column(*, requirement: Requirement, steps: tuple[Step, ...]) -> list[Row]:
    (kind,) = requirement.columns.values()
    rows: list[Row] = [(value,) for value in near_zero_values(kind)]
    for step in steps:
        if step.operation == DIVIDE:
            rows += [(value,) for value in nearest_values(requirement=requirement, step=step)]
        elif step.operation in (ADD, SUBTRACT, MULTIPLY):
            rows += rows_beside_a_constant(requirement=requirement, step=step)
    return rows


def _two_columns(*, requirement: Requirement, steps: tuple[Step, ...]) -> list[Row]:
    first, second = requirement.columns.values()
    rows: list[Row] = []
    if any(step.operation != DIVIDE for step in steps):
        for left in decimal_extremes(first):
            rows += [(left.value, right.value) for right in decimal_extremes(second)]
    for step in steps:
        if not all(operand in requirement.columns for operand in step.operands):
            continue
        if step.operation == DIVIDE:
            rows += divide_rows(requirement=requirement, step=step)
        elif len(step.operands) == len(requirement.columns):
            rows += rows_between_columns(requirement=requirement, step=step)
    return rows
