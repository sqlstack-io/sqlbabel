"""The values every floating-point column must be tested on."""

from __future__ import annotations

import math

from scripts.form_requirements._helpers.floats import (
    float_of,
    largest_float,
    smallest_float,
)
from scripts.form_requirements.constants import DIGITS_OF, FLOAT_VALUES
from scripts.form_requirements.models import FloatType


def float_extremes(kind: FloatType) -> tuple[str | None, ...]:
    """NULL, both zeros, both infinities, NaN, both ends, and where whole numbers start to gap."""
    numbers: list[float] = [float_of(text=text, kind=kind) for text in FLOAT_VALUES]
    largest: float = largest_float(kind)
    numbers += [largest, -largest, smallest_float(kind), math.ldexp(1, DIGITS_OF[kind.bits])]
    return (None, *(repr(number) for number in numbers))
