"""What a maths function of 64-bit floating-point numbers gives, without the platform's own functions."""

from __future__ import annotations

import math
from collections.abc import Callable
from decimal import Context, Decimal
from fractions import Fraction

from scripts.form_requirements._helpers.floats import nearest_float
from scripts.form_requirements.constants import (
    COSECANT,
    FIRST_PRECISION,
    LARGEST_ANGLE_DIGITS,
    LOG_OF_ONE_PLUS,
    LONG_SIDE,
)
from scripts.form_requirements.models import FloatResult, FloatType


def maths_result(*, function: str, numbers: list[float], kind: FloatType) -> FloatResult:
    """The exact answer rounded once to `kind`, or what C says where there is none."""
    first: float = numbers[0]
    if function == LONG_SIDE:
        if any(math.isinf(number) for number in numbers):
            return FloatResult(number=math.inf, past=False)
        if any(math.isnan(number) for number in numbers) or not any(numbers):
            return FloatResult(number=math.nan if any(numbers) else 0.0, past=False)
        return _settled(
            work=lambda context: _long_side(numbers=numbers, context=context), kind=kind
        )
    if math.isnan(first):
        return FloatResult(number=first, past=False)
    if function == LOG_OF_ONE_PLUS:
        if first <= -1 or math.isinf(first) or not first:
            special: float = math.nan if first < -1 else -math.inf if first == -1 else first
            return FloatResult(number=special, past=False)
        return _settled(work=lambda context: _log_of_one_plus(first, context), kind=kind)
    if math.isinf(first):
        return FloatResult(number=math.nan, past=False)
    is_sine: bool = function == COSECANT
    if not first:
        return FloatResult(number=math.copysign(math.inf, first) if is_sine else 1.0, past=False)
    return _settled(
        work=lambda context: context.divide(
            Decimal(1), _wave(angle=first, is_sine=is_sine, context=context)
        ),
        kind=kind,
    )


def _settled(*, work: Callable[[Context], Decimal], kind: FloatType) -> FloatResult:
    """More digits are used until they settle the rounding."""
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


def _long_side(*, numbers: list[float], context: Context) -> Decimal:
    square: Fraction = sum((Fraction(number) ** 2 for number in numbers), Fraction(0))
    return context.sqrt(context.divide(Decimal(square.numerator), Decimal(square.denominator)))


def _log_of_one_plus(number: float, context: Context) -> Decimal:
    """Near zero, the first terms of its series, whose next one is past every digit used."""
    exact: Decimal = Decimal(number)
    if abs(number) < 10.0**-context.prec:
        return context.subtract(exact, context.divide(context.multiply(exact, exact), Decimal(2)))
    wide: Context = Context(prec=3 * context.prec)
    return wide.ln(wide.add(Decimal(1), exact))


def _wave(*, angle: float, is_sine: bool, context: Context) -> Decimal:
    """The sine or cosine. The angle is first brought within an eighth of a turn, with enough of pi for the largest one."""
    wide: Context = Context(prec=context.prec + LARGEST_ANGLE_DIGITS)
    quarter: Decimal = wide.divide(_pi(wide), Decimal(2))
    exact: Decimal = Decimal(angle)
    turns: int = int(wide.divide(exact, quarter).to_integral_value())
    rest: Decimal = wide.subtract(exact, wide.multiply(Decimal(turns), quarter))
    place: int = (turns + (0 if is_sine else 1)) % 4
    size: Decimal = _series(rest=rest, starts_at=place % 2, context=context)
    return -size if place >= 2 else size


def _series(*, rest: Decimal, starts_at: int, context: Context) -> Decimal:
    """Taylor's series for the sine, or for the cosine when it `starts_at` 1."""
    power: int = 0 if starts_at else 1
    term: Decimal = Decimal(1) if starts_at else context.plus(rest)
    square: Decimal = context.multiply(rest, rest)
    total: Decimal = term
    while term and term.adjusted() > total.adjusted() - context.prec - 1:
        power += 2
        term = context.divide(-context.multiply(term, square), Decimal(power * (power - 1)))
        total = context.add(total, term)
    return total


def _pi(context: Context) -> Decimal:
    """Machin's formula."""
    unit: int = 10 ** (context.prec + 10)
    found: int = 4 * (4 * _inverse_tangent(5, unit) - _inverse_tangent(239, unit))
    return context.divide(Decimal(found), Decimal(unit))


def _inverse_tangent(one_over: int, unit: int) -> int:
    term: int = unit // one_over
    total, odd, sign = term, 1, 1
    while term:
        term //= one_over**2
        odd, sign = odd + 2, -sign
        total += sign * (term // odd)
    return total
