"""The floating-point numbers at and beside both ends of a whole-number type."""

from __future__ import annotations

import math

from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.models import WholeType


def ends_of_whole(kind: WholeType) -> tuple[str, ...]:
    """The number nearest each end, and the next one either side of it."""
    found: list[str] = []
    for limit in whole_limits(kind):
        end: float = float(limit)
        outward: float = math.copysign(math.inf, end)
        found += [repr(end), repr(math.nextafter(end, 0)), repr(math.nextafter(end, outward))]
    return tuple(found)
