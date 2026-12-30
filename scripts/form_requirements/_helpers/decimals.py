"""Exact numbers counted in steps of their last decimal."""

from __future__ import annotations

from scripts.form_requirements.models import DecimalType


def largest_steps(kind: DecimalType) -> int:
    """The type's largest value."""
    return 10**kind.precision - 1


def decimal_text(*, steps: int, kind: DecimalType) -> str:
    """The value `steps` stands for, with every decimal shown."""
    sign: str = "-" if steps < 0 else ""
    digits: str = str(abs(steps)).rjust(kind.scale + 1, "0")
    whole: str = digits[: len(digits) - kind.scale]
    return f"{sign}{whole}.{digits[len(whole) :]}" if kind.scale else f"{sign}{digits}"
