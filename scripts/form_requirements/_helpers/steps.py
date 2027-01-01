"""Pairs of values counted in steps of their last decimals."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import largest_steps
from scripts.form_requirements.constants import MULTIPLY, SIGNED_128_LIMIT, SUBTRACT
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


def past_38_digits(
    *, operator: str, left: DecimalType, right: DecimalType, scale: int, digits: int
) -> list[tuple[int, int]]:
    """Pairs that give the largest number 128 bits hold, what rounds past it, and those beside."""
    unit: int = 10 ** (scale - digits)
    last: int = (SIGNED_128_LIMIT - 1) // unit * unit
    points: list[int] = [last, SIGNED_128_LIMIT - 1 - unit // 2]
    points += [last - times * unit + unit // 2 for times in (0, 1, 2)]
    totals: list[int] = []
    for point in points:
        for size in (point - 1, point, point + 1):
            totals += [size, -size]
    totals += [SIGNED_128_LIMIT - 1, -SIGNED_128_LIMIT, 1 - SIGNED_128_LIMIT]
    held: list[int] = [one for one in totals if -SIGNED_128_LIMIT <= one < SIGNED_128_LIMIT]
    if operator == MULTIPLY:
        pairs: list[tuple[int, int]] = [(total // 2, 2) for total in held if total % 2 == 0]
    else:
        pairs = [_split(total=total, left=left, right=right) for total in held]
    if operator == SUBTRACT:
        pairs = [(one, -other) for one, other in pairs]
    return [
        (one, other)
        for one, other in pairs
        if abs(one) <= largest_steps(left) and abs(other) <= largest_steps(right)
    ]


def _split(*, total: int, left: DecimalType, right: DecimalType) -> tuple[int, int]:
    """Two sides as even as their decimals allow, which add up to `total` last digits."""
    apart: int = 10 ** abs(left.scale - right.scale)
    coarse: int = total // 2 // apart
    fine: int = total - coarse * apart
    return (coarse, fine) if left.scale < right.scale else (fine, coarse)
