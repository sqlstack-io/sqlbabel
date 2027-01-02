"""Rows of an operation that has a judge of its own."""

from __future__ import annotations

from scripts.form_progress.main.casts.judge_cast_row import judge_cast_row
from scripts.form_progress.main.powers.judge_decimal_power import judge_decimal_power
from scripts.form_progress.main.roots.judge_decimal_root import judge_decimal_root
from scripts.form_progress.main.roundings.judge_rounded_twice import judge_rounded_twice
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer, Row


def judge_own_rule(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    differences: list[str],
    target: str,
) -> bool | None:
    """Whether the two answers are right together. `None` when no judge knows the operation."""
    is_right: bool | None = judge_cast_row(
        requirement=requirement, row=row, pair=pair, differences=differences
    )
    if is_right is None:
        is_right = judge_rounded_twice(
            requirement=requirement, row=row, pair=pair, differences=differences
        )
    for judge in (judge_decimal_root, judge_decimal_power):
        if is_right is None:
            is_right = judge(
                requirement=requirement,
                row=row,
                pair=pair,
                differences=differences,
                target=target,
            )
    return is_right
