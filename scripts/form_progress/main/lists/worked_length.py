"""The length of a list, its failures, and how far it may be off."""

from __future__ import annotations

import math

from scripts.form_progress.constants import (
    INFINITY_OR_ZERO,
    LENGTH_OF,
    NULL_IN_LIST,
    OUT_OF_RANGE,
    PAST,
)
from scripts.form_progress.models import Step, WorkedFloat
from scripts.form_progress.types import Values
from scripts.form_requirements._helpers.floats import elements_of
from scripts.form_requirements.main.floats.list_length import list_length
from scripts.form_requirements.main.floats.list_steps import list_steps
from scripts.form_requirements.models import FloatResult


def worked_length(*, step: Step, values: Values) -> WorkedFloat:
    """A NULL list gives NULL, and a NULL inside one fails. 0 and infinity are certain."""
    (column,) = step.operands
    text: str | None = values[str(column)]
    if text is None:
        return WorkedFloat(number=None, errors=frozenset(), past=False, too_large=False)
    elements: list[float | None] = elements_of(text)
    numbers: list[float] = [number for number in elements if number is not None]
    if len(numbers) < len(elements):
        errors: frozenset[str] = frozenset({NULL_IN_LIST})
        return WorkedFloat(number=None, errors=errors, past=False, too_large=False)
    found: FloatResult = list_length(of=step.settings[LENGTH_OF], numbers=numbers)
    fails: bool = found.past and step.settings[PAST] != INFINITY_OR_ZERO
    is_certain: bool = not found.number or not math.isfinite(found.number)
    return WorkedFloat(
        number=found.number,
        errors=frozenset({OUT_OF_RANGE}) if fails else frozenset(),
        past=found.past,
        too_large=False,
        steps=0 if is_certain else list_steps(of=step.settings[LENGTH_OF], count=len(numbers)),
    )
