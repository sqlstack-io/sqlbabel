"""How far the length of a list may be from the exact one."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import (
    DIGITS_OF,
    LARGEST_POWER,
    LARGEST_SIZE,
    SUM_OF_SIZES,
    SUM_OF_SQUARES,
)


def list_steps(*, of: str, numbers: list[float]) -> int:
    """The proven limit in neighbouring numbers. Each rounding is half a last digit off at most."""
    count: int = len(numbers)
    unit: Fraction = Fraction(1, 2 ** DIGITS_OF[64])
    added: int = count - 1
    if of == LARGEST_SIZE or added < 1:
        return 0
    if added * unit >= 1:
        raise OverflowError
    if of == SUM_OF_SQUARES:
        squares: list[Fraction] = [Fraction(number) ** 2 for number in numbers]
        tiny: int = sum(0 < square < Fraction(2) ** (1 - LARGEST_POWER[64]) for square in squares)
        return math.ceil(count / (1 - count * unit)) + 1 + math.ceil(Fraction(tiny, 2))
    gap: Fraction = added * unit / (1 - added * unit)
    if of == SUM_OF_SIZES:
        return math.ceil(gap / unit) + 1
    return math.ceil(gap / (2 * unit) + 1) + 1
