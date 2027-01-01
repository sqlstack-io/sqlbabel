"""The whole numbers a rounding to tens and up must be tested on."""

from __future__ import annotations

from scripts.form_requirements._helpers.wholes import holds, whole_limits
from scripts.form_requirements.models import WholeType


def whole_rounding(*, kind: WholeType, digits: int) -> tuple[int, ...]:
    """Both sides of where answers change, near zero and near both ends of the type."""
    unit: int = 10 ** max(-digits, 0)
    if unit == 1:
        return ()
    low, high = whole_limits(kind)
    half: int = unit // 2
    found: list[int] = []
    for whole in (0, 1, 2, high // unit - 1, high // unit):
        for past in (0, 1, half - 1, half, half + 1, unit - 1):
            number: int = whole * unit + past
            found += [number, -number]
    for past in (0, 1, half - 1, half, half + 1, unit - 1):
        found.append(-(-low // unit) * unit - past)
    return tuple(number for number in dict.fromkeys(found) if holds(kind=kind, number=number))
