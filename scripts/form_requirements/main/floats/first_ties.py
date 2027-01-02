"""The first whole numbers halfway between two floating-point ones."""

from __future__ import annotations

from scripts.form_requirements.constants import DIGITS_OF
from scripts.form_requirements.models import FloatType


def first_ties(kind: FloatType) -> tuple[int, ...]:
    """Both signs of the first one that goes down to an even number, and the first that goes up."""
    last: int = 2 ** DIGITS_OF[kind.bits]
    return (last + 1, -last - 1, last + 3, -last - 3)
