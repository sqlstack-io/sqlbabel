"""Whether a number rounded into a BIGINT can be NaN or past an end of it."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.steps import constant_of, kind_of
from scripts.form_progress.constants import (
    AS_FLOAT,
    FLOAT_DIVIDE,
    INT64_BITS,
    NEVER,
    POSSIBLE,
    SMALL_BITS,
)
from scripts.form_progress.models import Requirement, Step
from scripts.form_requirements.models import WholeType


def bigint_ends(*, step: Step, requirement: Requirement) -> str:
    """A quotient of whole numbers cannot when the first is small or the second is a written one."""
    (operand,) = step.operands
    if not isinstance(operand, Step) or operand.operation != FLOAT_DIVIDE:
        return POSSIBLE
    kinds: list[WholeType] = [
        kind
        for side in operand.operands
        if isinstance(side, Step)
        and side.operation == AS_FLOAT
        and isinstance(
            kind := kind_of(operand=side.operands[0], requirement=requirement), WholeType
        )
    ]
    if len(kinds) != len(operand.operands):
        return POSSIBLE
    (divided,) = (side for side in operand.operands[1:] if isinstance(side, Step))
    inside: object = divided.operands[0]
    written: str | None = (
        constant_of(divided)
        if isinstance(inside, str) and inside not in requirement.columns
        else None
    )
    is_halved: bool = written is not None and abs(Fraction(written)) > 1
    first: WholeType = kinds[0]
    is_inside: bool = is_halved and first.signed and first.bits <= INT64_BITS
    return NEVER if first.bits <= SMALL_BITS or is_inside else POSSIBLE
