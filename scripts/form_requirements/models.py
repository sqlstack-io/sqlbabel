"""Column types, and the values required of them."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class DecimalType:
    """An exact number of `precision` digits, `scale` of them after the point."""

    precision: int
    scale: int


@dataclass(frozen=True)
class WholeType:
    """A whole number of `bits` bits, one of them the sign when `signed`."""

    bits: int
    signed: bool


@dataclass(frozen=True)
class FloatType:
    """A floating-point number of `bits` bits: 32 or 64."""

    bits: int


@dataclass(frozen=True)
class ListType:
    """A list of floating-point numbers of `bits` bits. Its value is written as `[1, nan, NULL]`."""

    bits: int


@dataclass(frozen=True)
class TruthType:
    """True or false, which is not 1 or 0."""


@dataclass(frozen=True)
class TextType:
    """Text, compared letter by letter."""


@dataclass(frozen=True)
class FloatResult:
    """An operation's answer. `past` is one too large, or rounded to zero from another number."""

    number: float
    past: bool


@dataclass(frozen=True)
class Extreme:
    """A value a type must be tested on, as text; `None` is NULL."""

    name: str
    value: str | None


@dataclass(frozen=True)
class DivideCase:
    """A pair of numbers a divide must be tested on; `None` is NULL."""

    name: str
    dividend: str | None
    divisor: str | None


@dataclass(frozen=True)
class RoundingPair:
    """A dividend and divisor, in steps of their last decimals, and where their answer falls."""

    name: str
    dividend: int
    divisor: int


@dataclass(frozen=True)
class NestedDivide:
    """`dividend / divisor`, whose answer is divided by, or divides, one of the two again."""

    dividend: DecimalType
    divisor: DecimalType
    inner_decimals: int
    inner_is_dividend: bool
    other_is_dividend: bool
    decimals: int
    rounding: str
