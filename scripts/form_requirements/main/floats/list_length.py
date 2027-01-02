"""The length of a list as a vector, worked out with exact fractions."""

from __future__ import annotations

import math
from fractions import Fraction
from itertools import accumulate

from scripts.form_requirements._helpers.floats import nearest_float
from scripts.form_requirements.constants import LARGEST_SIZE, SUM_OF_SIZES, SUM_OF_SQUARES
from scripts.form_requirements.models import FloatResult, FloatType


def list_length(*, of: str, numbers: list[float]) -> FloatResult:
    """Exact sums, of rounded squares under a root. `past` only if adding in order is too large."""
    double: FloatType = FloatType(64)
    sizes: list[float] = [abs(number) for number in numbers]
    if of == LARGEST_SIZE:
        known: list[float] = [size for size in sizes if not math.isnan(size)]
        return FloatResult(number=max(known, default=0.0), past=False)
    if any(math.isnan(size) for size in sizes):
        return FloatResult(number=math.nan, past=False)
    if math.inf in sizes:
        return FloatResult(number=math.inf, past=False)
    terms: list[float] = sizes if of == SUM_OF_SIZES else [size * size for size in sizes]
    first: int = terms.index(math.inf) if math.inf in terms else len(terms)
    overflows: bool = math.inf in accumulate(terms[:first])
    if first < len(terms):
        return FloatResult(number=math.inf, past=overflows)
    total: Fraction = sum(map(Fraction, terms), Fraction(0))
    if of == SUM_OF_SQUARES and total:
        total = sum((Fraction(size) ** 2 for size in sizes), Fraction(0))
    if math.isinf(nearest_float(value=total, kind=double)):
        return FloatResult(number=math.inf, past=overflows)
    if of in (SUM_OF_SIZES, SUM_OF_SQUARES):
        return FloatResult(number=nearest_float(value=total, kind=double), past=False)
    return FloatResult(number=_root(total), past=False)


def _root(value: Fraction) -> float:
    """The square root rounded once. It is never halfway between two floating-point numbers."""
    shift: int = max(0, 256 - value.numerator.bit_length() + value.denominator.bit_length())
    shift += shift % 2
    whole: int = (value.numerator << shift) // value.denominator
    root: int = math.isqrt(whole)
    is_exact: bool = root * root * value.denominator == value.numerator << shift
    near: Fraction = Fraction(2 * root + (not is_exact), 2)
    return nearest_float(value=near / 2 ** (shift // 2), kind=FloatType(64))
