"""A floating-point number rounded into a whole-number type, as Databricks does it."""

from __future__ import annotations

import math

from scripts.form_requirements._helpers.rounded import rounded_float
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.models import WholeType


def rounded_into(*, value: float, rounding: str, kind: WholeType) -> int:
    """Worked out as a whole number of any size. Past an end it is that end, and for NaN 0."""
    low, high = whole_limits(kind)
    if math.isnan(value):
        return 0
    if math.isinf(value):
        return high if value > 0 else low
    return max(low, min(high, int(rounded_float(value=value, rounding=rounding, keeps_sign=False))))
