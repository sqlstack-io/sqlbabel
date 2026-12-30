"""One side of a whole-number operation, given the other and the answer wanted."""

from __future__ import annotations

from scripts.form_requirements._helpers.wholes import holds, whole_limits
from scripts.form_requirements.constants import ADD, MULTIPLY
from scripts.form_requirements.models import WholeType


def tried(*, kind: WholeType, written: int | None) -> tuple[int, ...]:
    """The values a side starts from: the number written there, or small ones and both ends."""
    return (-7, -1, 0, 1, 7, *whole_limits(kind)) if written is None else (written,)


def is_asked(*, kind: WholeType, written: int | None, number: int) -> bool:
    """Whether a side can be this number."""
    return holds(kind=kind, number=number) if written is None else number == written


def firsts(*, operator: str, target: int, second: int) -> tuple[int, ...]:
    """The first sides that give `target`, or come nearest."""
    if operator == MULTIPLY:
        return _around(target=target, other=second)
    return (target - second if operator == ADD else target + second,)


def seconds(*, operator: str, target: int, first: int) -> tuple[int, ...]:
    """The second sides that give `target`, or come nearest."""
    if operator == MULTIPLY:
        return _around(target=target, other=first)
    return (target - first if operator == ADD else first - target,)


def _around(*, target: int, other: int) -> tuple[int, ...]:
    return tuple(target // other + more for more in (-1, 0, 1)) if other else ()
