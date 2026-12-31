"""One floating-point answer beside another."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import float_answer, is_answer
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress.constants import (
    EXACT,
    FLOAT_LIMITS,
    KNOWN_DIFFERENCE,
    LAST_DIGITS,
    LONG_DIGITS,
    NULL_WHEN_LARGE,
    OUT_OF_RANGE,
    OVERFLOW_DIFFERS,
    TOO_LARGE,
    TRUTHS,
    WRAPPED,
    WRONG,
)
from scripts.form_progress.main.judging.last_steps import last_steps
from scripts.form_progress.main.judging.missed_failure import missed_failure
from scripts.form_progress.main.judging.must_fail import must_fail
from scripts.form_progress.main.judging.null_float import is_null_float
from scripts.form_progress.models import Allowance, Requirement, Step, WorkedFloat
from scripts.form_progress.types import Answer, Operand, Row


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
    if own is None and must_fail(
        operand=requirement.asks,
        values=values_of(requirement=requirement, row=row),
        requirement=requirement,
    ):
        return WRONG
    same: bool = own == theirs
    if isinstance(own, str) and isinstance(theirs, str):
        same = is_answer(requirement=requirement, answer=theirs, number=float(TRUTHS.get(own, own)))
    asked: Operand = requirement.asks
    digits: str | None = LAST_DIGITS.get(asked.operation) if isinstance(asked, Step) else None
    if same and digits is None:
        return EXACT
    if missed_failure(requirement=requirement, row=row, pair=pair) in differences:
        return KNOWN_DIFFERENCE
    if is_null_float(requirement=requirement, row=row, pair=pair):
        return KNOWN_DIFFERENCE if NULL_WHEN_LARGE in differences else WRONG
    source: WorkedFloat = float_answer(requirement=requirement, row=row)
    other: frozenset[str] = frozenset({LONG_DIGITS, WRAPPED}.intersection(differences))
    target: WorkedFloat = float_answer(requirement=requirement, row=row, differences=other)
    limits: list[Allowance] = [
        last_steps(worked=source, warehouse=requirement.warehouse),
        last_steps(worked=target, warehouse=target_warehouse or requirement.warehouse),
    ]
    if same:
        is_right: bool = isinstance(theirs, dict) or is_answer(
            requirement=requirement, answer=theirs, number=target.number, allowed=limits[1]
        )
        return EXACT if is_right else WRONG
    if digits not in differences or FLOAT_LIMITS not in differences:
        limits = _named(limits=limits, sides=(source, target), digits=digits in differences)
    if {"error": OUT_OF_RANGE} in pair:
        others: list[Answer] = [one for one in pair if one != {"error": OUT_OF_RANGE}]
        expected: WorkedFloat = target if theirs in others else source
        if None in others and must_fail(
            operand=asked,
            values=values_of(requirement=requirement, row=row),
            requirement=requirement,
        ):
            return WRONG
        if any(
            one["error"] not in expected.errors
            if isinstance(one, dict)
            else not is_answer(
                requirement=requirement,
                answer=one,
                number=expected.number,
                allowed=limits[theirs in others],
            )
            for one in others
        ):
            return WRONG
        if target.too_large and WRAPPED in other:
            return KNOWN_DIFFERENCE
        if source.too_large and TOO_LARGE in differences:
            return OVERFLOW_DIFFERS
        past: bool = source.past or target.past
        return KNOWN_DIFFERENCE if past and FLOAT_LIMITS in differences else WRONG
    agreed: bool = all(
        is_answer(requirement=requirement, answer=one, number=worked.number, allowed=allowed)
        for one, worked, allowed in zip(pair, (source, target), limits, strict=True)
    )
    return KNOWN_DIFFERENCE if (other or any(one.steps for one in limits)) and agreed else WRONG


def _named(
    *, limits: list[Allowance], sides: tuple[WorkedFloat, WorkedFloat], digits: bool
) -> list[Allowance]:
    """What is left of the limits when the last digits, or an answer past the top, is not named."""
    return [
        allowed if digits and not side.steps_past else Allowance()
        for side, allowed in zip(sides, limits, strict=True)
    ]
