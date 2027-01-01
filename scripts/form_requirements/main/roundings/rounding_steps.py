"""The numbers a rounding must be tested on, in steps of their last decimal."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import largest_steps
from scripts.form_requirements.models import DecimalType


def rounding_steps(*, kind: DecimalType, digits: int) -> tuple[int, ...]:
    """Both sides of where answers change, near zero and near the largest value."""
    unit: int = 10 ** max(kind.scale - digits, 0)
    largest: int = largest_steps(kind)
    if unit == 1:
        return ()
    half: int = unit // 2
    found: list[int] = []
    for whole in (0, 1, 2, max(largest // unit - 1, 0), largest // unit):
        for past in (0, 1, half - 1, half, half + 1, unit - 1):
            steps: int = whole * unit + past
            if steps <= largest:
                found += [steps, -steps]
    return tuple(dict.fromkeys(found))
