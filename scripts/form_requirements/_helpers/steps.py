"""Pairs of values counted in steps of their last decimals."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import largest_steps
from scripts.form_requirements.models import DecimalType


def step_sizes(kind: DecimalType) -> tuple[int, ...]:
    """The smallest, a small odd one that divides nothing evenly, and the largest."""
    return tuple(step for step in (1, 7, largest_steps(kind)) if step <= largest_steps(kind))


def signed_pairs(
    *, pairs: set[tuple[int, int]], left: DecimalType, right: DecimalType
) -> tuple[tuple[int, int], ...]:
    """Every sign of each pair the types hold."""
    found: list[tuple[int, int]] = []
    for first, second in sorted(pairs):
        if 0 <= first <= largest_steps(left) and abs(second) <= largest_steps(right):
            found += [(first, second), (first, -second), (-first, second), (-first, -second)]
    return tuple(found)
