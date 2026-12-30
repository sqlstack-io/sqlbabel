"""The pairs a rounding of their floating-point quotient must be tested on."""

from __future__ import annotations

import math

from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements.constants import HALVES_TESTED
from scripts.form_requirements.models import DecimalType, FloatType
from scripts.form_requirements.types import NumberType


def rounded_quotients(kind: NumberType) -> tuple[tuple[str, str], ...]:
    """Both signs of whole numbers and halves up to 3.5, and the quotients next to them."""
    pairs: list[tuple[str, str]] = []
    for twice in range(HALVES_TESTED):
        if isinstance(kind, FloatType):
            near: list[float] = [
                math.nextafter(twice, -math.inf),
                float(twice),
                math.nextafter(twice, math.inf),
            ]
            for number in near:
                pairs += [(repr(number), "2.0"), (repr(-number), "2.0")]
        elif isinstance(kind, DecimalType):
            size: int = 10 ** (kind.precision - 2)
            divisor: str = decimal_text(steps=2 * size, kind=kind)
            for steps in (twice * size - 1, twice * size, twice * size + 1):
                pairs += [
                    (decimal_text(steps=steps, kind=kind), divisor),
                    (decimal_text(steps=-steps, kind=kind), divisor),
                ]
    return tuple(dict.fromkeys(pairs))
