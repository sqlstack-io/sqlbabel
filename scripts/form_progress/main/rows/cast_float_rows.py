"""The input rows that a floating-point number cast to a decimal must be answered on."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, constant_of, kind_of
from scripts.form_progress.constants import (
    ADD,
    BESIDE_IN_PRODUCT,
    BESIDE_IN_SUM,
    CAST_PAIRS,
    FLOAT_OPERATIONS,
    SUBTRACT,
)
from scripts.form_progress.exceptions import UnsupportedColumnsError
from scripts.form_progress.main.rows.side_that_gives import side_that_gives
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.floats import float_of
from scripts.form_requirements.constants import QUOTIENT
from scripts.form_requirements.main.floats.decimal_edges import decimal_edges
from scripts.form_requirements.models import FloatType
from scripts.form_requirements.types import AnswerType, NumberType


def cast_float_rows(*, requirement: Requirement, cast: Step, digits: int) -> list[Row]:
    """The values whose cast, alone or after one calculation, is beside a point where it changes."""
    (inside,) = cast.operands
    kind: AnswerType | None = kind_of(operand=inside, requirement=requirement)
    if not isinstance(kind, FloatType):
        raise UnsupportedColumnsError(requirement.sql)
    edges: tuple[str, ...] = decimal_edges(digits=digits, kind=kind)
    operator: str | None = (
        FLOAT_OPERATIONS.get(inside.operation) if isinstance(inside, Step) else None
    )
    if operator is None or not isinstance(inside, Step):
        return [(value,) for value in edges]
    places: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in inside.operands
    ]
    if None in places:
        written: str | None = constant_of(inside.operands[places.index(None)])
        if written is None:
            raise UnsupportedColumnsError(requirement.sql)
        pairs: list[Row] = _beside(
            edges=edges,
            operator=operator,
            other=written,
            is_second=places[0] is None,
            kind=next(iter(requirement.columns.values())),
        )
        alone: list[Row] = [(value,) for value, _ in pairs]
        return [row for row in alone if are_held(requirement=requirement, row=row)]
    kinds: list[NumberType] = [requirement.columns[name] for name in places if name]
    rows: list[Row] = _stored_pairs(kinds)
    for other in BESIDE_IN_SUM if operator in (ADD, SUBTRACT) else BESIDE_IN_PRODUCT:
        rows += _beside(edges=edges, operator=operator, other=other, is_second=False, kind=kinds[0])
    if places != list(requirement.columns):
        rows = [(other, value) for value, other in rows]
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _beside(
    *, edges: tuple[str, ...], operator: str, other: str, is_second: bool, kind: NumberType
) -> list[Row]:
    """Each value of one side whose answer is at an edge, and the other side. None gives zero."""
    found: list[Row] = []
    for edge in edges:
        number: float = float(edge)
        if not math.isfinite(number) or (is_second and operator == QUOTIENT and not number):
            continue
        value: str = side_that_gives(
            answer=Fraction(edge), operator=operator, other=other, is_second=is_second, kind=kind
        )
        found.append((value, other))
    return found


def _stored_pairs(kinds: list[NumberType]) -> list[Row]:
    """Numbers at both ends, as two floating-point columns hold them. Nothing for other types."""
    found: list[Row] = []
    for pair in CAST_PAIRS:
        stored: list[str | None] = []
        for text, kind in zip(pair, kinds, strict=True):
            if not isinstance(kind, FloatType):
                return []
            stored.append(None if text is None else repr(float_of(text=text, kind=kind)))
        found.append(tuple(stored))
    return found
