"""The pairs an add, a subtract or a multiply of two whole numbers must be tested on."""

from __future__ import annotations

from itertools import product

from scripts.form_requirements._helpers.whole_sides import firsts, is_asked, seconds, tried
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.models import WholeType


def whole_pairs(
    *,
    operator: str,
    left: WholeType,
    right: WholeType,
    result: WholeType,
    written: tuple[int | None, int | None] = (None, None),
) -> tuple[tuple[int, int], ...]:
    """Answers at each end of the result's type and just past it. A `written` side has one value."""
    low, high = whole_limits(result)
    targets: tuple[int, ...] = (low - 1, low, high, high + 1)
    first_side, second_side = written
    pairs: set[tuple[int, int]] = set()
    for target, second in product(targets, tried(kind=right, written=second_side)):
        pairs |= {
            (first, second) for first in firsts(operator=operator, target=target, second=second)
        }
    for target, first in product(targets, tried(kind=left, written=first_side)):
        pairs |= {
            (first, second) for second in seconds(operator=operator, target=target, first=first)
        }
    return tuple(
        (first, second)
        for first, second in sorted(pairs)
        if is_asked(kind=left, written=first_side, number=first)
        and is_asked(kind=right, written=second_side, number=second)
    )
