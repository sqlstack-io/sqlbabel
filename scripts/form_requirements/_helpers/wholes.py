"""The numbers a whole-number type holds, and the sides that give one."""

from __future__ import annotations

from scripts.form_requirements.constants import ADD, MULTIPLY
from scripts.form_requirements.models import WholeType


def whole_limits(kind: WholeType) -> tuple[int, int]:
    """The smallest and the largest."""
    if kind.signed:
        return -(2 ** (kind.bits - 1)), 2 ** (kind.bits - 1) - 1
    return 0, 2**kind.bits - 1


def holds(*, kind: WholeType, number: int) -> bool:
    """Whether the type holds this number."""
    low, high = whole_limits(kind)
    return low <= number <= high


def wrapped(*, kind: WholeType, number: int) -> int:
    """What is left of a number once it has gone round the type's ends."""
    low, high = whole_limits(kind)
    return (number - low) % (high - low + 1) + low


def whole_name(kind: WholeType) -> str:
    """Such as `int64` or `uint8`."""
    return f"{'' if kind.signed else 'u'}int{kind.bits}"


def whole_type(name: str) -> WholeType:
    """The type `whole_name` gives this name."""
    sign, bits = name.split("int")
    return WholeType(bits=int(bits), signed=not sign)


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
