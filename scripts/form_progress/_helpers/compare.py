"""One warehouse's saved answers beside another's."""

from __future__ import annotations

from decimal import Decimal
from fractions import Fraction

from scripts.form_progress._helpers.meaning import too_large_answer
from scripts.form_progress.constants import (
    DIVIDE_BY_ZERO,
    EXACT,
    KNOWN_DIFFERENCE,
    NOT_READ,
    NOT_TESTED,
    NULL_OVER_ZERO,
    OUT_OF_RANGE,
    OVERFLOW_DIFFERS,
    REFUSED,
    WRONG,
)
from scripts.form_progress.models import AnswerFile, Requirement, SavedAnswers, Shown
from scripts.form_progress.types import Answer, Operand, Row
from scripts.form_requirements.models import DecimalType


def direction_outcome(
    *,
    requirement: Requirement,
    rows: tuple[Row, ...],
    shown: Shown,
    target: str,
    answers: dict[str, AnswerFile],
) -> str:
    """What the SQL written now for `target` is, judged by what `target` really answered."""
    written: dict[str, object] = shown.written.get(target, {})
    sql: object = written.get("sql")
    if not isinstance(sql, str):
        return REFUSED if shown.tree else NOT_READ
    columns: tuple[tuple[str, DecimalType], ...] = tuple(requirement.columns.items())
    own: SavedAnswers | None = answers[requirement.warehouse].saved.get((requirement.sql, columns))
    theirs: SavedAnswers | None = answers[target].saved.get((sql, columns))
    if own is None or theirs is None or not set(rows) <= own.answers.keys() & theirs.answers.keys():
        return NOT_TESTED
    differences: object = written.get("differences")
    allowed: bool = isinstance(differences, list) and NULL_OVER_ZERO in differences
    overflows: bool = False
    for row in rows:
        if _same(
            left=own.answers[row],
            right=theirs.answers[row],
            every_digit=requirement.warehouse == target,
        ):
            continue
        if _is_overflow(
            requirement=requirement, row=row, pair=(own.answers[row], theirs.answers[row])
        ):
            overflows = True
        elif not (
            allowed
            and own.answers[row] == {"error": DIVIDE_BY_ZERO}
            and theirs.answers[row] is None
            and _is_null_over_zero(requirement=requirement, row=row)
        ):
            return WRONG
    if overflows:
        return OVERFLOW_DIFFERS
    return KNOWN_DIFFERENCE if differences else EXACT


def _same(*, left: Answer, right: Answer, every_digit: bool) -> bool:
    """Equal numbers are the same whatever zeros follow them, except on the source warehouse."""
    if isinstance(left, str) and isinstance(right, str) and not every_digit:
        return Decimal(left) == Decimal(right)
    return left == right


def _is_overflow(*, requirement: Requirement, row: Row, pair: tuple[Answer, Answer]) -> bool:
    """One side fails and the other gives the right number, which the answer's type cannot hold."""
    numbers: list[Fraction] = [Fraction(answer) for answer in pair if isinstance(answer, str)]
    return {"error": OUT_OF_RANGE} in pair and numbers == [
        too_large_answer(requirement=requirement, row=row)
    ]


def _is_null_over_zero(*, requirement: Requirement, row: Row) -> bool:
    """Whether a divide in the expression has NULL over a zero that is a column or a constant."""
    values: dict[str, str | None] = dict(zip(requirement.columns, row, strict=True))
    divides: list[tuple[Operand, Operand]] = [
        requirement.operands,
        *(one for one in requirement.operands if isinstance(one, tuple)),
    ]
    return any(
        _is_null(operand=left, values=values) and _is_zero(operand=right, values=values)
        for left, right in divides
    )


def _is_null(*, operand: Operand, values: dict[str, str | None]) -> bool:
    if isinstance(operand, tuple):
        return any(_is_null(operand=one, values=values) for one in operand)
    return values.get(operand, operand) is None


def _is_zero(*, operand: Operand, values: dict[str, str | None]) -> bool:
    if isinstance(operand, tuple):
        return False
    value: str | None = values.get(operand, operand)
    return value is not None and Decimal(value) == 0
