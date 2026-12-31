"""One floating-point answer beside another."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import float_answer, is_answer
from scripts.form_progress.constants import (
    EXACT,
    FLOAT_LIMITS,
    KNOWN_DIFFERENCE,
    LONG_DIGITS,
    MISSED_ZERO,
    OUT_OF_RANGE,
    OVERFLOW_DIFFERS,
    POWER_DIGITS,
    POWER_LIMITS,
    TOO_LARGE,
    WRAPPED,
    WRONG,
)
from scripts.form_progress.main.misses_zero import misses_zero
from scripts.form_progress.main.power_steps import power_steps
from scripts.form_progress.models import Requirement, WorkedFloat
from scripts.form_progress.types import Answer, Row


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
    if isinstance(own, str) and isinstance(theirs, str):
        if is_answer(requirement=requirement, answer=theirs, number=float(own)):
            return EXACT
    elif own == theirs:
        return EXACT
    if MISSED_ZERO in differences and misses_zero(requirement=requirement, row=row, pair=pair):
        return KNOWN_DIFFERENCE
    source: WorkedFloat = float_answer(requirement=requirement, row=row)
    other: frozenset[str] = frozenset({LONG_DIGITS, WRAPPED}.intersection(differences))
    target: WorkedFloat = float_answer(requirement=requirement, row=row, differences=other)
    limits: list[int] = [
        power_steps(base=worked.base, usual=usual, near_one=near_one)
        if POWER_DIGITS in differences and worked.base is not None
        else 0
        for worked, (usual, near_one) in (
            (source, POWER_LIMITS[requirement.warehouse]),
            (target, POWER_LIMITS[target_warehouse or requirement.warehouse]),
        )
    ]
    if {"error": OUT_OF_RANGE} in pair:
        others: list[Answer] = [one for one in pair if one != {"error": OUT_OF_RANGE}]
        expected: WorkedFloat = target if theirs in others else source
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
