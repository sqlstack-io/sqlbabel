"""One floating-point answer beside another."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import float_answer, is_answer
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress._helpers.steps import kind_of, steps_of
from scripts.form_progress.constants import (
    EXACT,
    FLOAT_LIMITS,
    HIDDEN_LIMITS,
    KNOWN_DIFFERENCE,
    LAST_DIGITS,
    LONG_DIGITS,
    MISSED_LARGE,
    MISSED_ROOT,
    NEGATIVE_ROOT,
    NULL_WHEN_LARGE,
    OUT_OF_RANGE,
    OVERFLOW_DIFFERS,
    ROOT_PAST_LIMITS,
    RULE,
    TOO_LARGE,
    TRUTHS,
    WRAPPED,
    WRONG,
)
from scripts.form_progress.main.judging.last_steps import last_steps
from scripts.form_progress.main.judging.missed_failure import missed_failure
from scripts.form_progress.main.judging.must_fail import must_fail
from scripts.form_progress.main.judging.null_float import is_null_float
from scripts.form_progress.main.judging.own_overflow import is_own_overflow
from scripts.form_progress.main.judging.root_past_limits import root_past_limits
from scripts.form_progress.main.roundings.rounded_by import rounded_by
from scripts.form_progress.models import Allowance, Requirement, Step, WorkedFloat
from scripts.form_progress.types import Answer, Operand, Row
from scripts.form_requirements.constants import ANY_TEXT
from scripts.form_requirements.models import WholeType


def float_row(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    differences: list[str],
    target_warehouse: str | None = None,
) -> str:
    """What the two answers to one row are. Most are compared to the last bit."""
    own, theirs = pair
    target: str = target_warehouse or requirement.warehouse
    is_any_text: bool = any(
        step.settings.get(RULE) == ANY_TEXT for step in steps_of(requirement.asks)
    )
    if (
        is_any_text
        and target != requirement.warehouse
        and not rounded_by(requirement=requirement, warehouse=target, differences=differences)
    ):
        return WRONG
    if not isinstance(own, dict) and must_fail(
        operand=requirement.asks,
        values=values_of(requirement=requirement, row=row),
        requirement=requirement,
        excuses=frozenset({MISSED_LARGE}),
    ):
        return WRONG
    if (
        theirs is None
        and target != requirement.warehouse
        and any(
            missed_failure(requirement=requirement, row=row, pair=(None, {"error": error}))
            == missed
            for error, missed in ((OUT_OF_RANGE, MISSED_LARGE), (NEGATIVE_ROOT, MISSED_ROOT))
        )
    ):
        return WRONG
    if not is_own_overflow(
        requirement=requirement,
        row=row,
        answer=theirs,
        warehouse=target,
        differences=frozenset({LONG_DIGITS, WRAPPED}.intersection(differences)),
    ):
        return WRONG
    if (
        MISSED_LARGE not in differences
        and missed_failure(requirement=requirement, row=row, pair=pair) == MISSED_LARGE
    ):
        return WRONG
    return _judged(
        requirement=requirement, row=row, pair=pair, differences=differences, warehouse=target
    )


def _judged(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    differences: list[str],
    warehouse: str,
) -> str:
    """The same for two answers that are shown as their warehouses show them."""
    _, theirs = pair
    same: bool = _is_same(requirement=requirement, pair=pair)
    asked: Operand = requirement.asks
    digits: str | None = LAST_DIGITS.get(asked.operation) if isinstance(asked, Step) else None
    elsewhere: Requirement | None = rounded_by(
        requirement=requirement, warehouse=warehouse, differences=differences
    )
    if same and digits is None and elsewhere is None:
        return EXACT
    if missed_failure(requirement=requirement, row=row, pair=pair) in differences:
        return KNOWN_DIFFERENCE
    if is_null_float(requirement=requirement, row=row, pair=pair):
        return KNOWN_DIFFERENCE if NULL_WHEN_LARGE in differences else WRONG
    if root_past_limits(requirement=requirement, row=row, pair=pair):
        return KNOWN_DIFFERENCE if ROOT_PAST_LIMITS in differences else WRONG
    source: WorkedFloat = float_answer(requirement=requirement, row=row)
    other: frozenset[str] = frozenset({LONG_DIGITS, WRAPPED}.intersection(differences))
    target: WorkedFloat = float_answer(
        requirement=elsewhere or requirement, row=row, differences=other
    )
    limits: list[Allowance] = [
        last_steps(worked=source, warehouse=requirement.warehouse),
        last_steps(worked=target, warehouse=warehouse),
    ]
    named: list[Allowance] = [
        allowed
        if digits in differences and (FLOAT_LIMITS in differences or not side.steps_past)
        else Allowance()
        for side, allowed in zip((source, target), limits, strict=True)
    ]
    if same:
        is_replay: bool = warehouse == requirement.warehouse or not target.steps_past
        is_right: bool = isinstance(theirs, dict) or is_answer(
            requirement=requirement,
            answer=theirs,
            number=target.number,
            allowed=(limits if is_replay else named)[1],
        )
        return EXACT if is_right else WRONG
    if {"error": OUT_OF_RANGE} in pair:
        others: list[Answer] = [one for one in pair if one != {"error": OUT_OF_RANGE}]
        expected: WorkedFloat = target if theirs in others else source
        if None in others and must_fail(
            operand=asked,
            values=values_of(requirement=requirement, row=row),
            requirement=requirement,
            excuses=frozenset(differences) & {HIDDEN_LIMITS if theirs is None else MISSED_LARGE},
        ):
            return WRONG
        if any(
            one["error"] not in expected.errors
            if isinstance(one, dict)
            else not is_answer(
                requirement=requirement,
                answer=one,
                number=expected.number,
                allowed=named[theirs in others],
            )
            for one in others
        ):
            return WRONG
        if target.too_large and WRAPPED in other:
            return KNOWN_DIFFERENCE
        if source.too_large and TOO_LARGE in differences:
            return OVERFLOW_DIFFERS
        return (
            KNOWN_DIFFERENCE
            if FLOAT_LIMITS in differences and (source.past or target.past)
            else WRONG
        )
    agreed: bool = all(
        is_answer(requirement=requirement, answer=one, number=worked.number, allowed=allowed)
        for one, worked, allowed in zip(pair, (source, target), named, strict=True)
    )
    return (
        KNOWN_DIFFERENCE
        if agreed and (other or elsewhere or any(one.steps for one in named))
        else WRONG
    )


def _is_same(*, requirement: Requirement, pair: tuple[Answer, Answer]) -> bool:
    """Whether both are one answer. A whole number is never turned into floating point."""
    own, theirs = pair
    if not isinstance(own, str) or not isinstance(theirs, str):
        return own == theirs
    is_whole: bool = isinstance(
        kind_of(operand=requirement.asks, requirement=requirement), WholeType
    )
    number: float = int(own) if is_whole else float(TRUTHS.get(own, own))
    return is_answer(requirement=requirement, answer=theirs, number=number)
