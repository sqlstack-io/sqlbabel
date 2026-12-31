"""Whether a number is below zero, zero or above it."""

from __future__ import annotations

from fractions import Fraction


def sign_of(number: Fraction | float) -> int:
    """-1, 0 or 1. Not for NaN, which each warehouse answers in its own way."""
    return (number > 0) - (number < 0)
