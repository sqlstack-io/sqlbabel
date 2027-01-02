"""One warehouse's saved answers beside another's."""

from __future__ import annotations

from decimal import Decimal
from fractions import Fraction
from typing import Any

from scripts.form_progress._helpers.meaning import (
    is_only_held,
    is_quotient_cut,
    is_wrapped,
    right_answer,
    values_of,
    worked_out,
)
from scripts.form_progress._helpers.shown import stored_columns
from scripts.form_progress._helpers.steps import (
    is_float_answer,
    names_of_wrong_answers,
)
from scripts.form_progress.constants import (
    BOTH_DIFFER,
    CAST_NULL,
    DIVIDE_BY_ZERO,
    DIVIDES,
    EXACT,
    EXTREMES,
    FLOAT_LIMITS,
    HOLDS_PAST_ITS_DIGITS,
    KNOWN_DIFFERENCE,
    MISSED_FAILURES,
    MISSED_LARGE,
    NOT_READ,
    NOT_TESTED,
    NULL_OVER_ZERO,
    NULL_WHEN_LARGE,
    NULLS,
    OUT_OF_RANGE,
    OVERFLOW_DIFFERS,
    OVERFLOWS,
    POSTGRES,
    QUOTIENT_DECIMALS,
    REFUSED,
    SEEDED,
    SKIPPED,
    TOO_LARGE,
    TOO_LARGE_ELSEWHERE,
    UNITS_IN_38_DIGITS,
    WHOLE_DIGITS,
    WRAPPED,
    WRAPPED_ROUNDING,
    WRONG,
    ZERO_SIGNS,
)
from scripts.form_progress.main.casts.is_lost_to_underflow import is_lost_to_underflow
from scripts.form_progress.main.casts.judge_cast_row import judge_cast_row
from scripts.form_progress.main.judging.child_fails import child_fails
from scripts.form_progress.main.judging.common_answered import is_common_answered
from scripts.form_progress.main.judging.common_failure import common_failure
from scripts.form_progress.main.judging.counts_too_large import counts_too_large
from scripts.form_progress.main.judging.float_row import float_row
from scripts.form_progress.main.judging.missed_failure import missed_failure
from scripts.form_progress.main.judging.null_when_large import is_null_when_large
from scripts.form_progress.main.judging.text_answer import text_answer
from scripts.form_progress.main.judging.too_large_elsewhere import is_too_large_elsewhere
from scripts.form_progress.main.roots.judge_decimal_root import judge_decimal_root
from scripts.form_progress.main.roundings.judge_rounded_twice import judge_rounded_twice
from scripts.form_progress.main.seeded.seeded_outcome import seeded_outcome
from scripts.form_progress.main.zeros.with_right_zeros import with_right_zeros
from scripts.form_progress.main.zeros.zero_sign_names import zero_sign_names
from scripts.form_progress.models import (
    AnswerFile,
    Requirement,
    SavedAnswers,
    Shown,
    Step,
    Worked,
)
from scripts.form_progress.types import Answer, Operand, Row, Values


def direction_outcome(
    *,
    requirement: Requirement,
    rows: tuple[Row, ...],
    shown: Shown,
    target: str,
    answers: dict[str, AnswerFile],
) -> str:
    """What the SQL written now for `target` is, judged by what `target` really answered."""
    if isinstance(requirement.asks, Step) and requirement.asks.operation == SEEDED:
        return seeded_outcome(
            requirement=requirement,
            step=requirement.asks,
            shown=shown,
            target=target,
            answers=answers,
        )
    written: dict[str, Any] = shown.written.get(target, {})
    sql: object = written.get("sql")
    if not isinstance(sql, str):
        return REFUSED if shown.tree else NOT_READ
    own: SavedAnswers | None = answers[requirement.warehouse].saved.get(
        (requirement.sql, tuple(requirement.columns.items()))
    )
    theirs: SavedAnswers | None = answers[target].saved.get(
        (sql, stored_columns(requirement=requirement, written=written))
    )
    if own is None or theirs is None or not set(rows) <= own.answers.keys() & theirs.answers.keys():
        return NOT_TESTED
    differences: list[str] = [str(name) for name in written.get("differences", [])]
    zeros: frozenset[str] = zero_sign_names(requirement=requirement, target=target)
    if ZERO_SIGNS.intersection(differences) != zeros:
        return WRONG
    differences = [name for name in differences if name not in zeros]
    pairs: dict[Row, tuple[Answer, Answer]] = with_right_zeros(
        requirement=requirement,
        pairs={row: (own.answers[row], theirs.answers[row]) for row in rows},
        target=target,
        differences=differences,
    )
    overflows: bool = False
    if isinstance(requirement.asks, Step) and requirement.asks.operation == WHOLE_DIGITS:
        return _text_outcome(
            requirement=requirement,
            step=requirement.asks,
            pairs=pairs,
            differences=differences,
            target=target,
        )
    is_float: bool = is_float_answer(operand=requirement.asks, requirement=requirement)
    for row, pair in pairs.items():
        if requirement.warehouse != target:
            is_right: bool | None = judge_cast_row(
                requirement=requirement,
                row=row,
                pair=pair,
                differences=differences,
            )
            if is_right is None:
                is_right = judge_rounded_twice(
                    requirement=requirement,
                    row=row,
                    pair=pair,
                    differences=differences,
                )
            if is_right is None:
                is_right = judge_decimal_root(
                    requirement=requirement,
                    row=row,
                    pair=pair,
                    differences=differences,
                    target=target,
                )
            if is_right is False:
                return WRONG
            if is_right:
                continue
        if is_float:
            outcome: str = float_row(
                requirement=requirement,
                row=row,
                pair=pair,
                differences=[name for name in differences if name in MISSED_FAILURES]
                if requirement.warehouse == target
                else differences,
                target_warehouse=target,
            )
            if outcome == WRONG:
                return WRONG
            overflows = overflows or outcome == OVERFLOW_DIFFERS
            continue
        if common_failure(requirement=requirement, row=row, named=differences):
            if not is_common_answered(
                requirement=requirement, row=row, theirs=pair[1], target=target
            ):
                return WRONG
            if isinstance(pair[1], dict) and TOO_LARGE not in differences:
                return WRONG
            continue
        if _same(left=pair[0], right=pair[1], every_digit=requirement.warehouse == target):
            if WRAPPED_ROUNDING in differences and _is_wrong_number(
                requirement=requirement, row=row, theirs=pair[1]
            ):
                return WRONG
            if requirement.warehouse != target and _hides_a_large_number(
                requirement=requirement, row=row, answer=pair[1]
            ):
                return WRONG
            continue
        missed: str | None = missed_failure(requirement=requirement, row=row, pair=pair)
        if missed in differences:
            continue
        if missed == MISSED_LARGE:
            return WRONG
        if _is_overflow(
            requirement=requirement, row=row, pair=pair, target=target, differences=differences
        ):
            if requirement.warehouse == target or TOO_LARGE not in differences:
                return WRONG
            overflows = True
        elif TOO_LARGE_ELSEWHERE in differences and is_too_large_elsewhere(
            requirement=requirement, row=row, pair=pair, target=target
        ):
            overflows = True
        elif not _is_allowed(
            requirement=requirement, row=row, pair=pair, target=target, differences=differences
        ):
            return WRONG
    others: bool = bool(zeros) or any(name not in OVERFLOWS for name in differences)
    if overflows:
        return BOTH_DIFFER if others else OVERFLOW_DIFFERS
    return KNOWN_DIFFERENCE if others else EXACT


def _text_outcome(
    *,
    requirement: Requirement,
    step: Step,
    pairs: dict[Row, tuple[Answer, Answer]],
    differences: list[str],
    target: str,
) -> str:
    """Both sides must be the text the tree gives, unless a cast failed or went round first."""
    others: set[str] = set(differences) - OVERFLOWS
    if others - {CAST_NULL, WRAPPED}:
        return WRONG
    for row, (own, theirs) in pairs.items():
        if requirement.warehouse == target:
            if own != theirs:
                return WRONG
            continue
        is_right: bool | None = judge_cast_row(
            requirement=requirement, row=row, pair=(own, theirs), differences=differences
        )
        if is_right:
            continue
        right: Answer = text_answer(requirement=requirement, step=step, row=row)
        if is_right is not False and (
            own == theirs == right
            or (
                WRAPPED in differences
                and theirs == right == {"error": OUT_OF_RANGE}
                and own == text_answer(requirement=requirement, step=step, row=row, wraps=True)
            )
        ):
            continue
        return WRONG
    return KNOWN_DIFFERENCE if others else EXACT


def _hides_a_large_number(*, requirement: Requirement, row: Row, answer: Answer) -> bool:
    """Whether both sides are NULL where only the source may miss a number too large."""
    failed: Answer = {"error": OUT_OF_RANGE}
    return (
        answer is None
        and missed_failure(requirement=requirement, row=row, pair=(None, failed)) == MISSED_LARGE
    )


def _is_wrong_number(*, requirement: Requirement, row: Row, theirs: Answer) -> bool:
    """Whether a warehouse said to give the right number does not, though the source agrees."""
    right: Worked = right_answer(requirement=requirement, row=row)
    return isinstance(theirs, str) and Fraction(theirs) != right.number


def _same(*, left: Answer, right: Answer, every_digit: bool) -> bool:
    """Equal numbers are the same whatever zeros follow them, except on the source warehouse."""
    if isinstance(left, str) and isinstance(right, str) and not every_digit:
        return Decimal(left) == Decimal(right)
    return left == right


def _is_allowed(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    target: str,
    differences: list[str],
) -> bool:
    """Whether a difference the writer named covers these two answers."""
    own, theirs = pair
    if NULL_WHEN_LARGE in differences and is_null_when_large(
        requirement=requirement, row=row, pair=pair
    ):
        return True
    if own == {"error": DIVIDE_BY_ZERO} and theirs is None:
        return NULL_OVER_ZERO in differences and _is_null_over_zero(
            operand=requirement.asks, values=dict(zip(requirement.columns, row, strict=True))
        )
    if target == POSTGRES and is_lost_to_underflow(requirement=requirement, row=row, pair=pair):
        return FLOAT_LIMITS in differences
    wrong_past: set[str] = names_of_wrong_answers(requirement)
    if wrong_past and wrong_past <= set(differences):
        if not is_wrapped(requirement=requirement, row=row, own=own):
            return False
        right: Worked = right_answer(requirement=requirement, row=row)
        if theirs != {"error": OUT_OF_RANGE}:
            return (
                isinstance(theirs, str)
                and Fraction(theirs) == right.number
                and not counts_too_large(
                    requirement=requirement,
                    values=values_of(requirement=requirement, row=row),
                    wraps=False,
                )
            )
        return right.too_large and (
            WRAPPED_ROUNDING not in wrong_past
            or is_too_large_elsewhere(
                requirement=requirement,
                row=row,
                pair=(str(right.number), theirs),
                target=target,
                units_held=UNITS_IN_38_DIGITS,
            )
        )
    return (
        QUOTIENT_DECIMALS in differences
        and isinstance(own, str)
        and isinstance(theirs, str)
        and is_quotient_cut(requirement=requirement, row=row, own=own, theirs=theirs)
    )


def _is_overflow(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    target: str,
    differences: list[str],
) -> bool:
    """One side fails for a large number, the other gives the answer or what a safe step hides."""
    if {"error": OUT_OF_RANGE} not in pair:
        return False
    others: list[Fraction | None] = [
        Fraction(answer) if isinstance(answer, str) else None
        for answer in pair
        if not isinstance(answer, dict)
    ]
    right: Worked = right_answer(requirement=requirement, row=row)
    if not right.too_large:
        return False
    if (
        isinstance(pair[0], str)
        and target in HOLDS_PAST_ITS_DIGITS
        and not is_too_large_elsewhere(
            requirement=requirement,
            row=row,
            pair=pair,
            target=target,
            units_held=UNITS_IN_38_DIGITS,
        )
    ):
        return False
    values: Values = values_of(requirement=requirement, row=row)
    if (
        pair[0] is None
        and target in HOLDS_PAST_ITS_DIGITS
        and is_only_held(requirement=requirement, values=values)
    ):
        return False
    if others != [None] and counts_too_large(requirement=requirement, values=values, wraps=True):
        return False
    if others == [right.number]:
        return others != [None] or not child_fails(
            operand=requirement.asks,
            values=values,
            requirement=requirement,
            target=target if pair[1] is None else None,
        )
    if NULL_WHEN_LARGE not in differences or pair[0] != {"error": OUT_OF_RANGE}:
        return False
    kept: Worked = worked_out(
        operand=requirement.asks, values=values, requirement=requirement, keeps_large=True
    )
    return others == [kept.number]


def _is_null_over_zero(*, operand: Operand, values: dict[str, str | None]) -> bool:
    """Whether a divide in the expression has NULL over a zero that is a column or a constant."""
    if not isinstance(operand, Step):
        return False
    if operand.operation in DIVIDES:
        left, right = operand.operands
        if _is_null(operand=left, values=values) and _is_zero(operand=right, values=values):
            return True
    return any(_is_null_over_zero(operand=one, values=values) for one in operand.operands)


def _is_null(*, operand: Operand, values: dict[str, str | None]) -> bool:
    if isinstance(operand, Step):
        nulls: list[bool] = [_is_null(operand=one, values=values) for one in operand.operands]
        skips: bool = operand.operation in EXTREMES and operand.settings[NULLS] == SKIPPED
        return all(nulls) if skips else any(nulls)
    return values.get(operand, operand) is None


def _is_zero(*, operand: Operand, values: dict[str, str | None]) -> bool:
    if isinstance(operand, Step):
        return False
    value: str | None = values.get(operand, operand)
    return value is not None and Decimal(value) == 0
