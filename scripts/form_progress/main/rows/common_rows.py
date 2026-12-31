"""The input rows a greatest common divisor or a lowest common multiple must be answered on."""

from __future__ import annotations

from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, kind_of
from scripts.form_progress.constants import MULTIPLY
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.main.wholes.whole_pairs import whole_pairs
from scripts.form_requirements.models import WholeType


def common_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Shared factors, the pair that needs the most steps, and multiples at the ends of the type."""
    names: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in step.operands
    ]
    kinds: list[WholeType] = [
        kind
        for one in step.operands
        if isinstance(kind := kind_of(operand=one, requirement=requirement), WholeType)
    ]
    if set(names) - {None} != set(requirement.columns) or not isinstance(step.result, WholeType):
        return []
    left, right = kinds
    pairs: set[tuple[int, int]] = set()
    for one, other in _sizes(min(whole_limits(left)[1], whole_limits(right)[1])):
        pairs |= set(product((one, -one), (other, -other)))
        pairs |= set(product((other, -other), (one, -one)))
    pairs |= set(whole_pairs(operator=MULTIPLY, left=left, right=right, result=step.result))
    rows: list[Row] = []
    for pair in sorted(pairs):
        texts: dict[str | None, str] = dict(zip(names, map(str, pair), strict=True))
        rows.append(tuple(texts[name] for name in requirement.columns))
    return [row for row in dict.fromkeys(rows) if are_held(requirement=requirement, row=row)]


def _sizes(largest: int) -> list[tuple[int, int]]:
    """Two numbers next to each other in Fibonacci's row need more steps than any smaller pair."""
    smaller, larger = 1, 1
    while smaller + larger <= largest:
        smaller, larger = larger, smaller + larger
    shared: int = largest - largest % 6
    return [
        (smaller, larger),
        (12, 18),
        (shared, shared // 2),
        (shared, shared // 3 * 2),
        (shared // 2, shared // 3),
        (shared, shared - 6),
    ]
