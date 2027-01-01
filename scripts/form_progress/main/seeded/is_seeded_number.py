"""Whether a saved answer is a number that a function with a seed can give."""

from __future__ import annotations

import math

from scripts.form_progress.constants import NORMAL_NUMBERS, WHOLE_NUMBERS
from scripts.form_progress.types import Answer


def is_seeded_number(*, function: str, answer: Answer) -> bool:
    """A number of the function's type and range. It says nothing about which one is right."""
    if not isinstance(answer, str):
        return False
    try:
        if function == WHOLE_NUMBERS:
            return -(2**63) <= int(answer) < 2**63
        number: float = float(answer)
    except ValueError:
        return False
    return math.isfinite(number) and (function == NORMAL_NUMBERS or 0 <= number < 1)
