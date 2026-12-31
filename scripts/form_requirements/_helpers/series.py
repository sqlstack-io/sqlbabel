"""Logarithms, sines and cosines to as many digits as a context has."""

from __future__ import annotations

from decimal import Context, Decimal

from scripts.form_requirements.constants import LARGEST_ANGLE_DIGITS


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
