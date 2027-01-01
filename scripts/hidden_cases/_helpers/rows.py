"""The rows a hidden case runs on."""

from __future__ import annotations

import math
from random import Random

from scripts.form_progress.constants import CLICKHOUSE
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.floats import float_of
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.constants import NULL_ELEMENT
from scripts.form_requirements.models import DecimalType, FloatType, ListType, WholeType
from scripts.form_requirements.types import NumberType
from scripts.hidden_cases.constants import (
    LARGEST_EXPONENT,
    LIST_LENGTHS,
    NULL_IN,
    RANDOM_ROWS,
    ZERO_IN,
)


def hidden_rows(*, requirement: Requirement, random: Random) -> tuple[Row, ...]:
    """The rows its types require, then random ones of every size."""
    kinds: tuple[NumberType, ...] = tuple(requirement.columns.values())
    null_lists: bool = requirement.warehouse != CLICKHOUSE
    drawn: list[Row] = [
        _row(kinds=kinds, null_lists=null_lists, random=random) for _ in range(RANDOM_ROWS)
    ]
    return tuple(dict.fromkeys((*required_rows(requirement), *drawn)))


def _row(*, kinds: tuple[NumberType, ...], null_lists: bool, random: Random) -> Row:
    return tuple(
        _list(kind=kind, holds_null=null_lists, random=random)
        if isinstance(kind, ListType)
        else _value(kind=kind, random=random)
        for kind in kinds
    )


def _list(*, kind: ListType, holds_null: bool, random: Random) -> str | None:
    """A list as text. It is NULL, or has a NULL in it, only on a warehouse that can hold one."""
    if holds_null and not random.randrange(NULL_IN):
        return None
    numbers: list[str | None] = [
        _value(kind=FloatType(kind.bits), random=random) for _ in range(random.choice(LIST_LENGTHS))
    ]
    written: list[str] = [one or NULL_ELEMENT for one in numbers if one or holds_null]
    return f"[{', '.join(written)}]"


def _value(*, kind: DecimalType | WholeType | FloatType, random: Random) -> str | None:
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
