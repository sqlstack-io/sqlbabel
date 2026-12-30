"""One warehouse's saved answers beside another's."""

from __future__ import annotations

from decimal import Decimal

from scripts.form_progress.constants import (
    DIVIDE_BY_ZERO,
    EXACT,
    KNOWN_DIFFERENCE,
    NOT_READ,
    NOT_TESTED,
    NULL_OVER_ZERO,
    REFUSED,
    WRONG,
)
from scripts.form_progress.main.required_rows import required_rows
from scripts.form_progress.models import AnswerFile, Requirement, SavedAnswers, Shown
from scripts.form_progress.types import Answer, Row


def direction_outcome(
    *,
    requirement: Requirement,
    shown: Shown,
    target: str,
    own: SavedAnswers | None,
    saved: AnswerFile,
) -> str:
    """What the SQL written now for `target` is, judged by what `target` really answered."""
    written: dict[str, object] = shown.written.get(target, {})
    sql: object = written.get("sql")
    if not isinstance(sql, str):
        return REFUSED if shown.tree else NOT_READ
    rows: tuple[Row, ...] = required_rows(requirement)
    theirs: SavedAnswers | None = saved.saved.get((sql, tuple(requirement.columns.items())))
    if own is None or theirs is None or not set(rows) <= own.answers.keys() & theirs.answers.keys():
        return NOT_TESTED
    differences: object = written.get("differences")
    allowed: bool = isinstance(differences, list) and NULL_OVER_ZERO in differences
    for row in rows:
        if _same(
            left=own.answers[row],
            right=theirs.answers[row],
            every_digit=requirement.warehouse == target,
        ):
            continue
        if not (
            allowed
            and own.answers[row] == {"error": DIVIDE_BY_ZERO}
            and theirs.answers[row] is None
            and _is_null_over_zero(requirement=requirement, row=row)
        ):
            return WRONG
    return KNOWN_DIFFERENCE if differences else EXACT


def _same(*, left: Answer, right: Answer, every_digit: bool) -> bool:
    """Equal numbers are the same whatever zeros follow them, except on the source warehouse."""
    if isinstance(left, str) and isinstance(right, str) and not every_digit:
        return Decimal(left) == Decimal(right)
    return left == right


def _is_null_over_zero(*, requirement: Requirement, row: Row) -> bool:
    values: dict[str, str | None] = dict(zip(requirement.columns, row, strict=True))
    left, right = requirement.operands
    divisor: str | None = values.get(right, right)
    return values.get(left, left) is None and divisor is not None and Decimal(divisor) == 0
