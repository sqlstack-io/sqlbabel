"""The product of a list in order, and its failures."""

from __future__ import annotations

from scripts.form_progress.constants import (
    EMPTY_IS_ZERO,
    EMPTY_PRODUCT,
    INFINITY_OR_ZERO,
    OUT_OF_RANGE,
    PAST,
)
from scripts.form_progress.models import Step, WorkedFloat
from scripts.form_progress.types import Values
from scripts.form_requirements._helpers.floats import elements_of
from scripts.form_requirements.main.floats.list_product import list_product
from scripts.form_requirements.models import FloatResult


def worked_product(*, step: Step, values: Values) -> WorkedFloat:
    """NULL for a NULL list and for one of NULLs only. An empty one is a setting of its own."""
    (column,) = step.operands
    text: str | None = values[str(column)]
    elements: list[float | None] = [] if text is None else elements_of(text)
    numbers: list[float] = [number for number in elements if number is not None]
    if not numbers:
        is_zero: bool = (
            text is not None and not elements and step.settings[EMPTY_PRODUCT] == EMPTY_IS_ZERO
        )
        nothing: float | None = 0.0 if is_zero else None
        return WorkedFloat(number=nothing, errors=frozenset(), past=False, too_large=False)
    found: FloatResult = list_product(numbers)
    fails: bool = found.past and step.settings[PAST] != INFINITY_OR_ZERO
    errors: frozenset[str] = frozenset({OUT_OF_RANGE}) if fails else frozenset()
    return WorkedFloat(number=found.number, errors=errors, past=found.past, too_large=False)
