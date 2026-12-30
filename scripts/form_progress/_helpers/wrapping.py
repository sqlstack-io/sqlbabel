"""Arithmetic in signed 128-bit whole numbers, as ClickHouse does it."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress.constants import ADD, MULTIPLY
from scripts.form_progress.models import Step
from scripts.form_requirements.constants import SIGNED_128_LIMIT


def signed_128(*, step: Step, numbers: list[Fraction], scales: list[int]) -> Fraction:
    """Lining up decimals and multiplying wrap round. Adding and subtracting raise an error."""
    left, right = numbers
    if step.operation == MULTIPLY:
        product: int = int(left * 10 ** scales[0]) * int(right * 10 ** scales[1])
        return Fraction(_wrapped(product), 10 ** sum(scales))
    unit: int = 10 ** max(scales)
    first, second = _wrapped(int(left * unit)), _wrapped(int(right * unit))
    total: int = first + second if step.operation == ADD else first - second
    if not -SIGNED_128_LIMIT <= total < SIGNED_128_LIMIT:
        raise OverflowError
    return Fraction(total, unit)


def _wrapped(number: int) -> int:
    return (number + SIGNED_128_LIMIT) % (2 * SIGNED_128_LIMIT) - SIGNED_128_LIMIT
