"""The input rows a requirement must be answered on."""

from __future__ import annotations

from itertools import product

from scripts.form_progress._helpers.meaning import kept_elsewhere
from scripts.form_progress._helpers.operation_rows import (
    divide_rows,
    extreme_values,
    float_rows,
    nearest_values,
    rows_behind_a_sign,
    rows_beside_a_constant,
    rows_between_columns,
    width_rows,
)
from scripts.form_progress._helpers.steps import column_of, steps_of
from scripts.form_progress.constants import (
    ABSOLUTE,
    ADD,
    AS_FLOAT,
    BUCKET,
    BUCKET_FLOAT,
    CAST_WHOLE,
    COMMON,
    COUNT_BITS,
    DECIMAL_POWER,
    DECIMAL_ROOT,
    DIVIDE,
    EXTREMES,
    FLOAT_EXTREMES,
    FLOAT_OPERATIONS,
    FLOAT_REMAINDER,
    HARD_NUMBERS,
    MULTIPLY,
    NEGATE,
    POWER,
    REMAINDER,
    REPLACE_FLOAT,
    ROUND,
    ROUND_QUOTIENT,
    ROUND_TO_BIGINT,
    ROUND_WHOLE,
    SEEDED,
    SQUARE_ROOT,
    SUBTRACT,
    WHOLE_DIGITS,
    WHOLE_DIVIDE,
    WHOLE_OPERATIONS,
    WHOLE_POWER,
)
from scripts.form_progress.main.rows.bucket_rows import bucket_rows
from scripts.form_progress.main.rows.cast_rows import cast_rows
from scripts.form_progress.main.rows.common_rows import common_rows
from scripts.form_progress.main.rows.cut_rows import cut_rows
from scripts.form_progress.main.rows.digit_rows import digit_rows
from scripts.form_progress.main.rows.extreme_rows import extreme_rows
from scripts.form_progress.main.rows.held_rows import held_rows
from scripts.form_progress.main.rows.maths_rows import maths_rows
from scripts.form_progress.main.rows.power_rows import power_rows
from scripts.form_progress.main.rows.product_over_column import product_over_column
from scripts.form_progress.main.rows.round_rows import round_rows
from scripts.form_progress.main.rows.square_root_rows import square_root_rows
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements.main.decimals.near_zero_values import near_zero_values
from scripts.form_requirements.models import DecimalType


def required_rows(requirement: Requirement) -> tuple[Row, ...]:
    """One value for each column, in the columns' order. Nobody writes these down by hand."""
    steps: tuple[Step, ...] = steps_of(requirement.asks)
    if SEEDED in [step.operation for step in steps]:
        return ((),)
    rows: list[Row] = (
        _one_column(requirement=requirement, steps=steps)
        if len(requirement.columns) == 1
        else _two_columns(requirement=requirement, steps=steps)
    )
    for step in steps:
        rows += float_rows(requirement=requirement, step=step)
        if step.operation in (NEGATE, ABSOLUTE):
            rows += rows_behind_a_sign(requirement=requirement, step=step)
        if step.operation in (ADD, SUBTRACT):
            rows += held_rows(requirement=requirement, step=step)
        if step.operation in (ROUND, ROUND_WHOLE, ROUND_QUOTIENT, ROUND_TO_BIGINT):
            rows += round_rows(requirement=requirement, step=step)
        if step.operation in (WHOLE_DIVIDE, REMAINDER, FLOAT_REMAINDER):
            rows += cut_rows(requirement=requirement, step=step)
        if step.operation == WHOLE_DIGITS:
            rows += digit_rows(requirement=requirement, step=step)
        if step.operation in (BUCKET, BUCKET_FLOAT):
            rows += bucket_rows(requirement=requirement, step=step)
        if step.operation == CAST_WHOLE:
            rows += cast_rows(requirement=requirement, step=step)
        if step.operation in (COUNT_BITS, WHOLE_POWER):
            rows += width_rows(requirement=requirement, step=step)
        if step.operation in COMMON:
            rows += common_rows(requirement=requirement, step=step)
        if step.operation in (POWER, DECIMAL_POWER):
            rows += power_rows(requirement=requirement, step=step)
        if step.operation in HARD_NUMBERS:
            rows += maths_rows(requirement=requirement, step=step)
        if step.operation in (SQUARE_ROOT, DECIMAL_ROOT):
            rows += square_root_rows(requirement=requirement, step=step)
        if step.operation in (*EXTREMES, *FLOAT_EXTREMES):
            rows += extreme_rows(requirement=requirement, step=step)
    return tuple(dict.fromkeys(rows))


def _one_column(*, requirement: Requirement, steps: tuple[Step, ...]) -> list[Row]:
    ((name, kind),) = requirement.columns.items()
    values: tuple[str | None, ...] = extreme_values(requirement=requirement, name=name)
    if isinstance(kind, DecimalType):
        values = near_zero_values(kind)
    rows: list[Row] = [(value,) for value in values]
    for step in steps:
        if step.operation == DIVIDE:
            rows += [(value,) for value in nearest_values(requirement=requirement, step=step)]
        elif step.operation in (ADD, SUBTRACT, MULTIPLY, *WHOLE_OPERATIONS):
            rows += rows_beside_a_constant(requirement=requirement, step=step)
    return rows


def _two_columns(*, requirement: Requirement, steps: tuple[Step, ...]) -> list[Row]:
    first, second = (
        extreme_values(requirement=requirement, name=name) for name in requirement.columns
    )
    rows: list[Row] = []
    if any(step.operation != DIVIDE for step in steps):
        rows += product(first, second)
    for step in steps:
        sides: list[str | None] = [
            column_of(operand=one, requirement=requirement) for one in step.operands
        ]
        if None in sides or len(set(sides)) < len(sides):
            kept: object = step.result or kept_elsewhere(requirement)
            if step.operation == DIVIDE and isinstance(kept, DecimalType):
                rows += product_over_column(requirement=requirement, divide=step, digits=kept.scale)
            continue
        if step.operation in (
            *FLOAT_OPERATIONS,
            FLOAT_REMAINDER,
            AS_FLOAT,
            WHOLE_DIVIDE,
            REMAINDER,
            POWER,
            *HARD_NUMBERS,
        ):
            continue
        if step.operation in (*EXTREMES, *FLOAT_EXTREMES, *COMMON, REPLACE_FLOAT):
            continue
        if step.operation == DIVIDE:
            rows += divide_rows(requirement=requirement, step=step)
        elif len(step.operands) == len(requirement.columns):
            rows += rows_between_columns(requirement=requirement, step=step)
    return rows or list(product(first, second))
