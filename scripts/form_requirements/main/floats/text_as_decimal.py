"""A floating-point number as a decimal, from the shortest text that reads back as it."""

from __future__ import annotations

import math
from decimal import ROUND_HALF_UP, Context, Decimal
from fractions import Fraction

from scripts.form_requirements.constants import MOST_FLOAT_DIGITS


def text_as_decimal(*, value: float, scale: int) -> Fraction | None:
    """Rounded once, halves away from zero, whatever its size. `None` for NaN and infinity."""
    if not math.isfinite(value):
        return None
    step: Decimal = Decimal(1).scaleb(-scale)
    context: Context = Context(prec=MOST_FLOAT_DIGITS, rounding=ROUND_HALF_UP)
    return Fraction(Decimal(repr(value)).quantize(step, context=context))
