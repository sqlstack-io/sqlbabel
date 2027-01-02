"""Input rows for a floating-point number rounded into a BIGINT."""

from __future__ import annotations

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import constant_of
from scripts.form_progress.constants import FLOAT_DIVIDE, FLOAT_OPERATIONS
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.constants import PROMOTED_QUOTIENTS
from scripts.form_requirements.main.floats.ends_of_whole import ends_of_whole
from scripts.form_requirements.main.floats.first_ties import first_ties
from scripts.form_requirements.main.floats.float_rounding import float_rounding
from scripts.form_requirements.main.roundings.rounded_pairs import rounded_pairs
from scripts.form_requirements.models import FloatType, WholeType


def bigint_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """A column or a sum at whole numbers, halves and both ends, or a quotient of whole numbers."""
    (operand,) = step.operands
    first, *others = requirement.columns.values()
    result: object = step.result
    rows: list[Row] = []
    if isinstance(operand, Step) and operand.operation == FLOAT_DIVIDE and not others:
        written: int = int(constant_of(operand.operands[1]) or 1)
        rows = [(str(number),) for number in _beside_multiples(divisor=written, result=result)]
    elif isinstance(operand, Step) and operand.operation == FLOAT_DIVIDE:
        rows = list(PROMOTED_QUOTIENTS)
    elif isinstance(first, FloatType) and isinstance(result, WholeType):
        ends: tuple[str, ...] = ends_of_whole(result)
        if not isinstance(operand, Step):
            rows = [(value,) for value in (*float_rounding(first), *ends)]
        elif others:
            rows = [(value, repr(0.0)) for value in ends]
            rows += rounded_pairs(operator=FLOAT_OPERATIONS[operand.operation], kind=first)
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _beside_multiples(*, divisor: int, result: object) -> list[int]:
    """Multiples of the divisor and the numbers beside them, where floating point loses digits."""
    found: list[int] = list(first_ties(FloatType(64)))
    largest: int = whole_limits(result)[1] if isinstance(result, WholeType) else 0
    for times in (1, 2, found[0] // divisor, largest // divisor):
        for beside in (-1, 0, 1):
            found += [times * divisor + beside, -times * divisor - beside]
    return found
