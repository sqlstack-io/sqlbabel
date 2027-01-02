"""Whether BigQuery can have given a zero the other sign."""

from __future__ import annotations

from itertools import product

from scripts.form_progress._helpers.floats import worked_float
from scripts.form_progress._helpers.meaning import values_of
from scripts.form_progress.constants import BOTH_ZEROS, MINUS_ZEROS
from scripts.form_progress.main.zeros.zero_signs import zero_signs
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.floats import is_same_float
from scripts.form_requirements.models import DecimalType, FloatType, WholeType


def has_other_sign(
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
    negated: product[tuple[str | None, ...]] = product(
        *(
            _either_sign(text=text, kind=kind)
            for text, kind in zip(row, requirement.columns.values(), strict=True)
        )
    )
    for one in dict.fromkeys(map(_as_stored, (*rows, *negated))):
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
    return text, text.removeprefix("-") if text.startswith("-") else f"-{text}"


def _as_stored(row: Row) -> Row:
    """BigQuery stores -0 as 0."""
    return tuple("0" if text in MINUS_ZEROS else text for text in row)
