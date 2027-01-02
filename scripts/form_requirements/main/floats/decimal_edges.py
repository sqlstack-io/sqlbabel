"""The floating-point numbers beside the points where `floor` and `ceil` with digits change."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements._helpers.floats import float_beside, nearest_float
from scripts.form_requirements.constants import EDGE_TIMES, TEXT_DECIMALS
from scripts.form_requirements.models import FloatType


def decimal_edges(*, digits: int, kind: FloatType) -> tuple[str, ...]:
    """Each number and its two neighbours of that width, as 64-bit texts, in both signs."""
    beside, limit = TEXT_DECIMALS[kind.bits]
    step: Fraction = Fraction(10) ** -digits
    numbers: list[Fraction] = [Fraction(text) for text in beside]
    numbers += [times * step for times in EDGE_TIMES if times * step < limit]
    found: list[float] = []
    for exact in numbers:
        number: float = nearest_float(value=exact, kind=kind)
        found += [number, *(float_beside(number=number, steps=one, kind=kind) for one in (-1, 1))]
    signed: list[str] = []
    for number in dict.fromkeys(found):
        signed += [repr(number), repr(-number)]
    return tuple(signed)
