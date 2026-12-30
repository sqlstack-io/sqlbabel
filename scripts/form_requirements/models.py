"""Column types, and the values required of them."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class DecimalType:
    """An exact number of `precision` digits, `scale` of them after the point."""

    precision: int
    scale: int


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
