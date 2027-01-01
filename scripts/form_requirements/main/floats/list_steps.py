"""How far the length of a list may be from the exact one."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_requirements.constants import DIGITS_OF, LARGEST_SIZE, SUM_OF_SIZES


def list_steps(*, of: str, count: int) -> int:
    """The proven limit in neighbouring numbers. Each addition is half a last digit off at most."""
    unit: Fraction = Fraction(1, 2 ** DIGITS_OF[64])
    added: int = count - 1
    if of == LARGEST_SIZE or added < 1:
        return 0
    if added * unit >= 1:
        raise OverflowError
    gap: Fraction = added * unit / (1 - added * unit)
    if of == SUM_OF_SIZES:
        return math.ceil(gap / unit) + 1
    return math.ceil(gap / (2 * unit) + 1) + 1
