"""Logarithms, sines, gamma and areas under the bell curve, to as many digits as asked."""

from __future__ import annotations

from decimal import Context, Decimal
from fractions import Fraction
from functools import cache

from scripts.form_requirements.constants import HALF, LARGEST_ANGLE_DIGITS


def long_side(*, numbers: list[float], context: Context) -> Decimal:
    """The square root of both squares added up."""
    square: Fraction = sum((Fraction(number) ** 2 for number in numbers), Fraction(0))
    return context.sqrt(context.divide(Decimal(square.numerator), Decimal(square.denominator)))


def log_of_one_plus(*, number: float, context: Context) -> Decimal:
    """Near zero, the first terms of its series, whose next one is past every digit used."""
    exact: Decimal = Decimal(number)
    if abs(number) < 10.0**-context.prec:
        return context.subtract(exact, context.divide(context.multiply(exact, exact), Decimal(2)))
    wide: Context = Context(prec=3 * context.prec)
    return wide.ln(wide.add(Decimal(1), exact))


def wave(*, angle: float, is_sine: bool, context: Context) -> Decimal:
    """The sine or cosine, once the angle is within an eighth of a turn."""
    wide: Context = Context(prec=context.prec + LARGEST_ANGLE_DIGITS)
    quarter: Decimal = wide.divide(_pi(wide), Decimal(2))
    exact: Decimal = Decimal(angle)
    turns: int = int(wide.divide(exact, quarter).to_integral_value())
    rest: Decimal = wide.subtract(exact, wide.multiply(Decimal(turns), quarter))
    half_turns, starts_at = divmod((turns + (0 if is_sine else 1)) % 4, 2)
    size: Decimal = _series(rest=rest, starts_at=starts_at, context=context)
    return context.minus(size) if half_turns else size


def log_gamma(*, number: float, context: Context) -> Decimal:
    """The logarithm of the size of gamma. Below a half, 1 less the number is used instead."""
    if number >= HALF:
        return _log_gamma_above(value=Decimal(number), context=context)
    turned: Decimal = Context(prec=1200).subtract(Decimal(1), Decimal(number))
    size: Decimal = context.abs(
        context.divide(_pi(context), _half_turns(number=number, context=context))
    )
    return context.subtract(context.ln(size), _log_gamma_above(value=turned, context=context))


def gamma(*, number: float, context: Context) -> Decimal:
    """Gamma of a number where it has a value."""
    size: Decimal = context.exp(log_gamma(number=number, context=context))
    is_below: bool = number < 0 and _half_turns(number=number, context=context) < 0
    return context.minus(size) if is_below else size


def error_function(*, number: float, is_rest: bool, context: Context) -> Decimal:
    """Twice the area under the bell curve up to `number`, or the rest of 1."""
    wide: Context = Context(prec=2 * context.prec + int(number * number))
    exact: Decimal = Decimal(number)
    square: Decimal = wide.multiply(exact, exact)
    term: Decimal = exact
    total: Decimal = exact
    odd: int = 1
    while term.adjusted() > total.adjusted() - wide.prec - 1:
        odd += 2
        term = wide.divide(wide.multiply(term, wide.multiply(Decimal(2), square)), Decimal(odd))
        total = wide.fma(term, Decimal(1), total)
    scale: Decimal = wide.divide(wide.exp(wide.minus(square)), wide.sqrt(_pi(wide)))
    area: Decimal = wide.multiply(wide.multiply(Decimal(2), scale), total)
    return wide.subtract(Decimal(1), area) if is_rest else area


def _half_turns(*, number: float, context: Context) -> Decimal:
    """The sine of `number` times pi."""
    whole: int = round(Fraction(number))
    rest: Fraction = Fraction(number) - whole
    part: Decimal = context.divide(Decimal(rest.numerator), Decimal(rest.denominator))
    size: Decimal = _series(rest=context.multiply(_pi(context), part), starts_at=0, context=context)
    return context.minus(size) if whole % 2 else size


def _log_gamma_above(*, value: Decimal, context: Context) -> Decimal:
    """Stirling's series, once the number is so large that its terms are below every digit used."""
    wide: Context = Context(prec=context.prec + 30)
    large: Decimal = value
    product: Decimal = Decimal(1)
    while large < context.prec:
        product = wide.multiply(product, large)
        large = wide.fma(large, Decimal(1), Decimal(1))
    power: Decimal = wide.multiply(wide.subtract(large, Decimal(HALF)), wide.ln(large))
    circle: Decimal = wide.sqrt(wide.multiply(Decimal(2), _pi(wide)))
    total: Decimal = wide.subtract(power, large)
    total = wide.fma(wide.ln(wide.divide(circle, product)), Decimal(1), total)
    for place, number in enumerate(_bernoulli(context.prec // 3), start=1):
        below: Decimal = wide.multiply(
            Decimal(2 * place * (2 * place - 1) * number.denominator),
            wide.power(large, 2 * place - 1),
        )
        total = wide.fma(wide.divide(Decimal(number.numerator), below), Decimal(1), total)
    return total


@cache
def _bernoulli(count: int) -> tuple[Fraction, ...]:
    """The even Bernoulli numbers from the second on, from the tangent numbers."""
    tangent: list[int] = [0, 1]
    for place in range(2, count + 1):
        tangent.append((place - 1) * tangent[-1])
    for start in range(2, count + 1):
        for place in range(start, count + 1):
            tangent[place] = (place - start) * tangent[place - 1] + (place - start + 2) * tangent[
                place
            ]
    return tuple(
        Fraction((-1) ** (place - 1) * 2 * place * tangent[place], 4**place * (4**place - 1))
        for place in range(1, count + 1)
    )


def _series(*, rest: Decimal, starts_at: int, context: Context) -> Decimal:
    """Taylor's series for the sine, or for the cosine when it `starts_at` 1."""
    power: int = 0 if starts_at else 1
    term: Decimal = Decimal(1) if starts_at else context.plus(rest)
    square: Decimal = context.multiply(rest, rest)
    total: Decimal = term
    while term and term.adjusted() > total.adjusted() - context.prec - 1:
        power += 2
        term = context.divide(context.multiply(term, square), Decimal(-power * (power - 1)))
        total = context.fma(term, Decimal(1), total)
    return total


def _pi(context: Context) -> Decimal:
    """Machin's formula."""
    unit: int = 10 ** (context.prec + 10)
    fifth: int = _inverse_tangent(one_over=5, unit=unit)
    found: int = 4 * (4 * fifth - _inverse_tangent(one_over=239, unit=unit))
    return context.divide(Decimal(found), Decimal(unit))


def _inverse_tangent(*, one_over: int, unit: int) -> int:
    term: int = unit // one_over
    total: int = term
    odd: int = 1
    sign: int = 1
    while term:
        term //= one_over**2
        odd += 2
        sign = -sign
        total += sign * (term // odd)
    return total
