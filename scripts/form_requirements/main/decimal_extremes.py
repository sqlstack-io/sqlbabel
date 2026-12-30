"""The values every decimal column must be tested on."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements.constants import NULL
from scripts.form_requirements.models import DecimalType, Extreme


def decimal_extremes(kind: DecimalType) -> tuple[Extreme, ...]:
    """NULL, zero, and the smallest and largest values on both sides of it."""
    largest: int = largest_steps(kind)
    steps: dict[str, int] = {
        "zero": 0,
        "smallest above zero": 1,
        "smallest below zero": -1,
        "largest": largest,
        "most negative": -largest,
    }
    return (
        NULL,
        *(Extreme(name, decimal_text(steps=count, kind=kind)) for name, count in steps.items()),
    )
