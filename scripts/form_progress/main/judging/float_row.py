"""One floating-point answer beside another."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import float_answer, is_answer
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress.constants import (
    EXACT,
    FLOAT_LIMITS,
    KNOWN_DIFFERENCE,
    LONG_DIGITS,
    NULL_WHEN_LARGE,
    OUT_OF_RANGE,
    OVERFLOW_DIFFERS,
    POWER,
    POWER_DIGITS,
    POWER_LIMITS,
    TOO_LARGE,
    TRUTHS,
    WRAPPED,
    WRONG,
)
from scripts.form_progress.main.judging.missed_failure import missed_failure
from scripts.form_progress.main.judging.must_fail import must_fail
from scripts.form_progress.main.judging.null_float import is_null_float
from scripts.form_progress.main.judging.power_steps import power_steps
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Answer, Operand, Row


def float_row(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    differences: list[str],
    target_warehouse: str | None = None,
) -> str:
    """What the two answers to one row are. All but a power is compared to the last bit."""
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
    if same and not (isinstance(asked, Step) and asked.operation == POWER):
        return EXACT
    if missed_failure(requirement=requirement, row=row, pair=pair) in differences:
        return KNOWN_DIFFERENCE
    if is_null_float(requirement=requirement, row=row, pair=pair):
        return KNOWN_DIFFERENCE if NULL_WHEN_LARGE in differences else WRONG
    source: WorkedFloat = float_answer(requirement=requirement, row=row)
    other: frozenset[str] = frozenset({LONG_DIGITS, WRAPPED}.intersection(differences))
    target: WorkedFloat = float_answer(requirement=requirement, row=row, differences=other)
    limits: list[int] = [
        0 if worked.base is None else power_steps(base=worked.base, usual=usual, near_one=near_one)
        for worked, (usual, near_one) in (
            (source, POWER_LIMITS[requirement.warehouse]),
            (target, POWER_LIMITS[target_warehouse or requirement.warehouse]),
        )
    ]
    if same:
        is_right: bool = isinstance(theirs, dict) or is_answer(
            requirement=requirement, answer=theirs, number=target.number, steps=limits[1]
        )
        return EXACT if is_right else WRONG
    if POWER_DIGITS not in differences:
        limits = [0, 0]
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
                steps=limits[theirs in others],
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
        is_answer(requirement=requirement, answer=one, number=worked.number, steps=steps)
        for one, worked, steps in zip(pair, (source, target), limits, strict=True)
    )
    return KNOWN_DIFFERENCE if (other or any(limits)) and agreed else WRONG
