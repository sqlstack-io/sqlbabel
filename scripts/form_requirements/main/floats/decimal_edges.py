"""The floating-point numbers beside the points where `floor` and `ceil` with digits change."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import (
    BESIDE_TEXT_DECIMALS,
    EDGE_TIMES,
    TEXT_DECIMAL_LIMIT,
)


def decimal_edges(*, digits: int) -> tuple[str, ...]:
    """Each number and its two neighbours, whose texts have 15, 16 or 17 digits, in both signs."""
    step: Fraction = Fraction(10) ** -digits
    numbers: list[float] = [float(text) for text in BESIDE_TEXT_DECIMALS]
    numbers += [float(times * step) for times in EDGE_TIMES if times * step < TEXT_DECIMAL_LIMIT]
    found: list[float] = []
    for number in numbers:
        found += [number, math.nextafter(number, 0), math.nextafter(number, math.inf)]
    signed: list[str] = []
    for number in dict.fromkeys(found):
        signed += [repr(number), repr(-number)]
    return tuple(signed)
