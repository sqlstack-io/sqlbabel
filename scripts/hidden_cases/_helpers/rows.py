"""The rows a hidden case runs on."""

from __future__ import annotations

import math
from random import Random

from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.floats import float_of
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.models import FloatType, WholeType
from scripts.form_requirements.types import NumberType
from scripts.hidden_cases.constants import LARGEST_EXPONENT, NULL_IN, RANDOM_ROWS, ZERO_IN


def hidden_rows(*, requirement: Requirement, random: Random) -> tuple[Row, ...]:
    """The rows its types require, then random ones of every size."""
    kinds: tuple[NumberType, ...] = tuple(requirement.columns.values())
    drawn: list[Row] = [_row(kinds=kinds, random=random) for _ in range(RANDOM_ROWS)]
    return tuple(dict.fromkeys((*required_rows(requirement), *drawn)))


def _row(*, kinds: tuple[NumberType, ...], random: Random) -> Row:
    return tuple(_value(kind=kind, random=random) for kind in kinds)


def _value(*, kind: NumberType, random: Random) -> str | None:
    if not random.randrange(NULL_IN):
        return None
    if isinstance(kind, WholeType):
        low, high = whole_limits(kind)
        return str(random.randint(low, high) // 2 ** random.randrange(kind.bits))
    if isinstance(kind, FloatType):
        largest: int = random.choice(LARGEST_EXPONENT[kind.bits])
        number: float = math.ldexp(random.uniform(-1, 1), random.randint(-largest, largest))
        return repr(float_of(text=repr(number), kind=kind))
    steps: int = 0
    if random.randrange(ZERO_IN):
        digits: int = random.randint(1, kind.precision)
        steps = random.randint(10 ** (digits - 1), 10**digits - 1) * random.choice((1, -1))
    return decimal_text(steps=steps, kind=kind)
