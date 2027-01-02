"""An answer of BigQuery's as it would be, had it not given a zero the other sign."""

from __future__ import annotations

from itertools import combinations, product

from scripts.form_progress._helpers.floats import is_answer, worked_float
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress._helpers.steps import is_float_answer, kind_of, steps_of
from scripts.form_progress.constants import BOTH_ZEROS, ZERO_SIGN, ZERO_SIGN_INSIDE
from scripts.form_progress.main.zeros.zero_signs import zero_signs
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Answer, Row, Values
from scripts.form_requirements._helpers.floats import is_same_float
from scripts.form_requirements.models import DecimalType, FloatType, WholeType


def with_right_zero(
    *,
    requirement: Requirement,
    row: Row,
    answer: Answer,
    names: frozenset[str],
    rows: tuple[Row, ...] = (),
) -> Answer:
    """`answer` itself, unless a sign that one of `rows` can give, or `row` negated, explains it."""
    if not names or not is_float_answer(operand=requirement.asks, requirement=requirement):
        return answer
    values: Values = values_of(requirement=requirement, row=row)
    right: WorkedFloat = worked_float(
        operand=requirement.asks, values=values, requirement=requirement
    )
    if right.number is None or is_answer(
        requirement=requirement, answer=answer, number=right.number
    ):
        return answer
    sites: tuple[Step, ...] = tuple(
        step
        for step in dict.fromkeys(steps_of(requirement.asks))
        if _has_other_sign(step=step, requirement=requirement, row=row, rows=rows)
    )
    for count in range(1, len(sites) + 1):
        for flipped in combinations(sites, count):
            other: WorkedFloat = worked_float(
                operand=requirement.asks,
                values=values,
                requirement=requirement,
                flipped=frozenset(flipped),
            )
            needed: str = ZERO_SIGN if right.number == other.number == 0 else ZERO_SIGN_INSIDE
            if (
                needed in names
                and other.number is not None
                and other.errors <= right.errors
                and is_answer(requirement=requirement, answer=answer, number=other.number)
            ):
                is_whole: bool = isinstance(
                    kind_of(operand=requirement.asks, requirement=requirement), WholeType
                )
                return str(int(right.number)) if is_whole else repr(right.number)
    return answer


def _has_other_sign(
    *, step: Step, requirement: Requirement, row: Row, rows: tuple[Row, ...]
) -> bool:
    """Whether `step` gives a zero for `row`, and a zero of the other sign for stored numbers."""
    if zero_signs(operand=step, requirement=requirement) != BOTH_ZEROS:
        return False
    given: float | None = worked_float(
        operand=step, values=values_of(requirement=requirement, row=row), requirement=requirement
    ).number
    if given is None or given != 0:
        return False
    others: list[Row] = [tuple(_as_stored(text) for text in one) for one in rows]
    others += product(
        *(
            _either_sign(text=text, kind=kind)
            for text, kind in zip(row, requirement.columns.values(), strict=True)
        )
    )
    for one in dict.fromkeys(others):
        found: float | None = worked_float(
            operand=step,
            values=values_of(requirement=requirement, row=one),
            requirement=requirement,
        ).number
        if found is not None and is_same_float(left=found, right=-given):
            return True
    return False


def _either_sign(*, text: str | None, kind: object) -> tuple[str | None, ...]:
    """The value and, where the column can hold it, the value with the other sign."""
    is_signed: bool = isinstance(kind, (FloatType, DecimalType)) or (
        isinstance(kind, WholeType) and kind.signed
    )
    if text is None or not is_signed:
        return (text,)
    other: str = text.removeprefix("-") if text.startswith("-") else f"-{text}"
    return tuple(dict.fromkeys((_as_stored(text), _as_stored(other))))


def _as_stored(text: str | None) -> str | None:
    """BigQuery stores -0 as 0."""
    return "0" if text in ("-0", "-0.0", "-0.0e0") else text
