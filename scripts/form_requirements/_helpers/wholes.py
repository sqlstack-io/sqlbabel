"""The numbers a whole-number type holds."""

from __future__ import annotations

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
