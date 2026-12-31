"""The input rows a whole-number divide or a remainder must be answered on."""

from __future__ import annotations

from decimal import Decimal
from itertools import product

from scripts.form_progress._helpers.steps import column_of
from scripts.form_progress.constants import WHOLE_DIVIDE
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements._helpers.wholes import holds, whole_limits
from scripts.form_requirements.models import DecimalType, WholeType
from scripts.form_requirements.types import NumberType


def cut_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Exact multiples of the divisor and one last digit either side, with every pair of signs."""
    names: list[str] = list(requirement.columns)
    places: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in step.operands
    ]
    if places[0] is None or (places[1] is None and isinstance(step.operands[1], Step)):
        return []
    dividend: NumberType = requirement.columns[places[0]]
    written: Decimal | None = None if places[1] else Decimal(str(step.operands[1]))
    divisor: NumberType = (
        requirement.columns[places[1]]
        if places[1]
        else DecimalType(38, max(0, -int(Decimal(str(step.operands[1])).as_tuple().exponent)))
    )
    rows: list[Row] = []
    for left, right in _pairs(
        dividend=dividend,
        divisor=divisor,
        written=None if written is None else abs(int(written.scaleb(_scale(divisor)))),
        most=_largest(step.result) if step.operation == WHOLE_DIVIDE else None,
    ):
        for one, other in product((left, -left), (right, -right)):
            if not _is_held(kind=dividend, steps=one) or not _is_held(kind=divisor, steps=other):
                continue
            texts: dict[str | None, str] = {
                places[1]: _text(steps=other, kind=divisor),
                places[0]: _text(steps=one, kind=dividend),
            }
            rows.append(tuple(texts[name] for name in names if name in texts))
    return [row for row in dict.fromkeys(rows) if len(row) == len(names)]


def _pairs(
    *, dividend: NumberType, divisor: NumberType, written: int | None, most: int | None
) -> list[tuple[int, int]]:
    """In steps of last decimals and above zero. `most` is the largest answer the type holds."""
    finer: int = 10 ** max(_scale(divisor) - _scale(dividend), 0)
    coarser: int = 10 ** max(_scale(dividend) - _scale(divisor), 0)
    largest: int = _largest(divisor) // finer
    sizes: tuple[int, ...] = (3, 10 ** (len(str(largest)) // 2), largest)
    found: list[tuple[int, int]] = []
    for steps in (written,) if written is not None else (size * finer for size in sizes):
        unit, rest = divmod(steps * coarser, finer)
        if not unit or rest:
            continue
        fits: int = _largest(dividend) // unit
        ends: tuple[int, ...] = () if most is None else (most, most + 1)
        for times in {one for one in (1, fits, *ends) if 0 < one <= fits}:
            found += [(times * unit + more, steps) for more in (-1, 0, 1)]
    return found


def _scale(kind: NumberType) -> int:
    return kind.scale if isinstance(kind, DecimalType) else 0


def _largest(kind: NumberType | None) -> int:
    """In steps of last decimals, but for an answer that is cut, which has none."""
    if isinstance(kind, WholeType):
        return whole_limits(kind)[1]
    return largest_steps(kind) if isinstance(kind, DecimalType) else 0


def _is_held(*, kind: NumberType, steps: int) -> bool:
    if isinstance(kind, WholeType):
        return holds(kind=kind, number=steps)
    return abs(steps) <= _largest(kind)


def _text(*, steps: int, kind: NumberType) -> str:
    return decimal_text(steps=steps, kind=kind) if isinstance(kind, DecimalType) else str(steps)
