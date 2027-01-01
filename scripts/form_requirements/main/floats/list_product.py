"""The product of a list, one multiply at a time."""

from __future__ import annotations

from scripts.form_requirements.constants import MULTIPLY
from scripts.form_requirements.main.floats.float_result import float_result
from scripts.form_requirements.models import FloatResult, FloatType


def list_product(numbers: list[float]) -> FloatResult:
    """Each step is exact, then rounded once. It is `past` if any step was, whatever came after."""
    found: FloatResult = FloatResult(number=1.0, past=False)
    for number in numbers:
        step: FloatResult = float_result(
            operator=MULTIPLY, left=found.number, right=number, kind=FloatType(64)
        )
        found = FloatResult(number=step.number, past=found.past or step.past)
    return found
