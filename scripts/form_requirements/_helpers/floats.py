"""Floating-point numbers, worked out with exact fractions."""

from __future__ import annotations

import math
import struct
from collections.abc import Callable
from decimal import Context, Decimal
from fractions import Fraction
from functools import cache

from scripts.form_requirements.constants import (
    DIGITS_OF,
    FAR_PAST,
    FIRST_PRECISION,
    LARGEST_POWER,
    LIST_WORD,
    MOST_EXACT_BITS,
    NULL_ELEMENT,
    SMALLEST_POWER,
    STORED_AS,
)
from scripts.form_requirements.models import FloatResult, FloatType, ListType


def float_name(kind: FloatType) -> str:
    """Such as `float64`."""
    return f"float{kind.bits}"


def to_digits(*, value: Fraction, digits: int, smallest_power: int | None = None) -> Fraction:
    """The nearest number of this many binary digits, and of two as near, the even one."""
    if not value:
        return value
    size: Fraction = abs(value)
    power: int = size.numerator.bit_length() - size.denominator.bit_length()
    if size < Fraction(2) ** power:
        power -= 1
    last: int = power - digits + 1
    if smallest_power is not None:
        last = max(last, smallest_power)
    step: Fraction = Fraction(2) ** last
    return round(value / step) * step


def nearest_float(*, value: Fraction, kind: FloatType) -> float:
    """`value` rounded once. Past the largest one it is infinity."""
    found: Fraction = to_digits(
        value=value, digits=DIGITS_OF[kind.bits], smallest_power=SMALLEST_POWER[kind.bits]
    )
    if abs(found) >= Fraction(2) ** (LARGEST_POWER[kind.bits] + 1):
        return math.inf if value > 0 else -math.inf
    return float(found) or (-0.0 if value < 0 else 0.0)


@cache
def float_of(*, text: str, kind: FloatType) -> float:
    """The number a warehouse wrote as `text`."""
    number: float = float(text)
    if not math.isfinite(number) or number == 0:
        return number
    return nearest_float(value=Fraction(text), kind=kind)


def float_beside(*, number: float, steps: int, kind: FloatType) -> float:
    """The number of `kind` that many steps further from zero than a positive one or zero."""
    as_float, as_bits = STORED_AS[kind.bits]
    (bits,) = struct.unpack(as_bits, struct.pack(as_float, number))
    (found,) = struct.unpack(as_float, struct.pack(as_bits, bits + steps))
    return float(found)


def both_beside(*, number: float, kind: FloatType) -> list[float]:
    """A number of `kind` that is not below zero, between the ones on either side of it."""
    below: float = float_beside(number=number, steps=-1, kind=kind) if number else number
    return [below, number, float_beside(number=number, steps=1, kind=kind)]


def is_same_float(*, left: float, right: float) -> bool:
    """The same number with the same sign, zero's included. Every NaN is the same."""
    if math.isnan(left) or math.isnan(right):
        return math.isnan(left) and math.isnan(right)
    return left == right and math.copysign(1, left) == math.copysign(1, right)


def largest_float(kind: FloatType) -> float:
    """The largest finite one."""
    return math.ldexp(2 - math.ldexp(1, 1 - DIGITS_OF[kind.bits]), LARGEST_POWER[kind.bits])


def smallest_float(kind: FloatType) -> float:
    """The smallest one above zero."""
    return math.ldexp(1, SMALLEST_POWER[kind.bits])


def exact_power(*, base: float, exponent: float, kind: FloatType) -> FloatResult:
    """What C's `pow` says, with the exact answer rounded once to `kind`."""
    is_odd: bool = math.isfinite(exponent) and exponent % 2 == 1
    if exponent == 0 or base == 1:
        return FloatResult(number=1.0, past=False)
    if math.isnan(base) or math.isnan(exponent):
        return FloatResult(number=math.nan, past=False)
    size: float = abs(base)
    sign: float = -1.0 if is_odd and math.copysign(1, base) < 0 else 1.0
    if math.isinf(exponent) or math.isinf(base) or not base:
        grows: bool = (size > 1) == (exponent > 0)
        limit: float = 1.0 if size == 1 else math.inf if grows else 0.0
        return FloatResult(number=sign * limit, past=False)
    if base < 0 and not exponent.is_integer():
        return FloatResult(number=math.nan, past=False)
    number: float = _rounded(size=size, exponent=exponent, kind=kind)
    return FloatResult(number=sign * number, past=math.isinf(number) or number == 0)


def _rounded(*, size: float, exponent: float, kind: FloatType) -> float:
    """`size` to the power, above zero. More digits are used until they settle the rounding."""
    power: Fraction = Fraction(exponent)
    root: Fraction | None = _exact_root(
        value=Fraction(size), halvings=power.denominator.bit_length() - 1
    )
    if root is not None:
        bits: int = max(root.numerator.bit_length(), root.denominator.bit_length())
        if abs(power.numerator) * bits <= MOST_EXACT_BITS:
            return nearest_float(value=root**power.numerator, kind=kind)
    digits: int = FIRST_PRECISION
    while True:
        context: Context = Context(prec=digits)
        logarithm: Decimal = context.multiply(context.ln(Decimal(size)), Decimal(exponent))
        if abs(logarithm) > FAR_PAST:
            return math.inf if logarithm > 0 else 0.0
        near: Fraction = Fraction(context.exp(logarithm))
        slack: Fraction = near / 10 ** (digits // 2)
        ends: set[float] = {nearest_float(value=near + part, kind=kind) for part in (-slack, slack)}
        if len(ends) == 1:
            return ends.pop()
        digits *= 2


def _exact_root(*, value: Fraction, halvings: int) -> Fraction | None:
    """The square root taken this many times, when each one is exact."""
    for _ in range(halvings):
        top, bottom = math.isqrt(value.numerator), math.isqrt(value.denominator)
        if top**2 != value.numerator or bottom**2 != value.denominator:
            return None
        value = Fraction(top, bottom)
    return value


def settled(*, work: Callable[[Context], Decimal], kind: FloatType) -> FloatResult:
    """What `work` comes to, with more digits until they settle the rounding."""
    digits: int = FIRST_PRECISION
    while True:
        near: Fraction = Fraction(work(Context(prec=digits)))
        slack: Fraction = abs(near) / 10 ** (digits // 2)
        ends: set[float] = {nearest_float(value=near + part, kind=kind) for part in (-slack, slack)}
        if len(ends) == 1:
            number: float = ends.pop()
            return FloatResult(number=number, past=math.isinf(number) or number == 0)
        if digits > FIRST_PRECISION * 2:
            return FloatResult(number=nearest_float(value=near, kind=kind), past=False)
        digits *= 2


def list_name(kind: ListType) -> str:
    """Such as `float64 list`."""
    return f"float{kind.bits}{LIST_WORD}"


def list_type(name: str) -> ListType | None:
    """The type with this name, if it is a list's."""
    is_list: bool = name.startswith("float") and name.endswith(LIST_WORD)
    return ListType(int(name.removeprefix("float").removesuffix(LIST_WORD))) if is_list else None


def elements_of(text: str) -> list[float | None]:
    """The numbers in `[1, nan, NULL]`."""
    inside: str = text.removeprefix("[").removesuffix("]")
    written: list[str] = inside.split(", ") if inside else []
    return [None if one == NULL_ELEMENT else float(one) for one in written]
