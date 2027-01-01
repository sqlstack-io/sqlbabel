"""The values every whole-number column must be tested on."""

from __future__ import annotations

from scripts.form_requirements._helpers.wholes import holds, whole_limits
from scripts.form_requirements.constants import NULL
from scripts.form_requirements.models import DecimalType, Extreme, WholeType


def whole_extremes(*, kind: WholeType, beside: tuple[DecimalType, ...] = ()) -> tuple[Extreme, ...]:
    """NULL, the values around zero and at both ends, and around the largest `beside` holds."""
    low, high = whole_limits(kind)
    numbers: dict[str, int] = {
        "zero": 0,
        "one": 1,
        "one below zero": -1,
        "largest": high,
        "one less than the largest": high - 1,
        "smallest": low,
        "one more than the smallest": low + 1,
    }
    for decimal in beside:
        limit: int = 10**decimal.precision
        numbers |= {
            f"largest of {decimal.precision} digits": limit - 1,
            f"first past {decimal.precision} digits": limit,
            f"most negative of {decimal.precision} digits": 1 - limit,
            f"first past {decimal.precision} digits below zero": -limit,
        }
    return (
        NULL,
        *(
            Extreme(name, str(number))
            for name, number in numbers.items()
            if holds(kind=kind, number=number)
        ),
    )
