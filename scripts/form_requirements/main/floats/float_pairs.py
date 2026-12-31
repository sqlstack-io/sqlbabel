"""The pairs that show how an operation rounds, and what it does at both ends."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements._helpers.floats import largest_float, nearest_float, smallest_float
from scripts.form_requirements.constants import (
    ADD,
    DIGITS_OF,
    LARGEST_POWER,
    MULTIPLY,
    QUOTIENT,
)
from scripts.form_requirements.models import FloatType


def float_pairs(*, operator: str, kind: FloatType) -> tuple[tuple[str, str], ...]:
    """Answers halfway between two numbers and just past it, at one and at both ends of `kind`."""
    digits: int = DIGITS_OF[kind.bits]
    largest, smallest = largest_float(kind), smallest_float(kind)
    gap: float = math.ldexp(1, 1 - digits)
    top: float = math.ldexp(1, LARGEST_POWER[kind.bits])
    tenth, fifth = (nearest_float(value=Fraction(1, one), kind=kind) for one in (10, 5))
    pairs: list[tuple[float, float]]
    if operator == MULTIPLY:
        pairs = [
            (top, 2.0),
            (top, 2 - gap),
            (smallest, 0.5),
            (smallest, 0.75),
            (tenth, 3.0),
            (1 + gap, 1 + gap),
        ]
    elif operator == QUOTIENT:
        pairs = [
            (top, 0.5),
            (largest, 1 - gap / 2),
            (smallest, 2.0),
            (smallest, 1.5),
            (1.0, 3.0),
            (2.0, 3.0),
            (1.0, tenth),
        ]
    else:
        half: float = math.ldexp(1, LARGEST_POWER[kind.bits] - digits)
        turn: int = 1 if operator == ADD else -1
        pairs = [
            (one, turn * other)
            for one, other in (
                (largest, half),
                (largest, half * (1 - gap)),
                (1.0, gap / 2),
                (1.0, gap / 2 * (1 + gap)),
                (tenth, fifth),
                (1.0, gap / 2 - 1),
                (2 / gap, 1.0),
            )
        ]
    signed: list[tuple[str, str]] = []
    for one, other in pairs:
        signed += [(repr(one), repr(other)), (repr(-one), repr(other))]
    return tuple(signed)
