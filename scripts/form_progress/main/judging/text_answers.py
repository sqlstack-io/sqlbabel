"""What a warehouse may answer where the answer is a whole number's digits."""

from __future__ import annotations

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import kind_of
from scripts.form_progress.constants import (
    BASE,
    BITS,
    CAPITAL,
    DIGITS_AND_LETTERS,
    DIGITS_BELOW_ZERO,
    ERROR,
    LETTERS,
    MINUS_SIGN,
    NUMBER_BELOW_ZERO,
    OUT_OF_RANGE,
    WHOLE_GROUPS_OF,
)
from scripts.form_progress.models import Requirement, Step, Worked
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements._helpers.wholes import holds
from scripts.form_requirements.models import WholeType
from scripts.form_requirements.types import AnswerType


def text_answers(*, requirement: Requirement, step: Step, row: Row, is_own: bool) -> list[Answer]:
    """The right text, NULL or failure. Bits that do not hold the number have no right text."""
    (operand,) = step.operands
    worked: Worked = worked_out(
        operand=operand, values=values_of(requirement=requirement, row=row), requirement=requirement
    )
    failed: Answer = {"error": OUT_OF_RANGE}
    if worked.too_large and is_own:
        return [failed]
    if worked.number is None:
        return [None]
    number: int = int(worked.number)
    kind: AnswerType | None = kind_of(operand=operand, requirement=requirement)
    below_zero: str | dict[str, int] = step.settings[DIGITS_BELOW_ZERO]
    if isinstance(below_zero, dict) and isinstance(kind, WholeType):
        shown: WholeType = WholeType(bits=below_zero[BITS], signed=kind.signed)
        if not holds(kind=shown, number=number):
            return [failed]
    right: Answer = _digits(step=step, number=number)
    return [right, failed] if worked.too_large else [right]


def _digits(*, step: Step, number: int) -> Answer:
    """The digits of `number`, or the failure where the step has none below zero."""
    below_zero: str | dict[str, int] = step.settings[DIGITS_BELOW_ZERO]
    if number < 0 and below_zero == ERROR:
        return {"error": NUMBER_BELOW_ZERO}
    size: int = abs(number)
    if isinstance(below_zero, dict) and number < 0:
        size = number + 2 ** below_zero[BITS]
    digits: str = _written(size=size, base=step.settings[BASE])
    group: int = step.settings[WHOLE_GROUPS_OF]
    padded: str = digits.zfill(-(-len(digits) // group) * group)
    signed: str = f"-{padded}" if number < 0 and below_zero == MINUS_SIGN else padded
    return signed if step.settings[LETTERS] == CAPITAL else signed.lower()


def _written(*, size: int, base: int) -> str:
    """A number from zero up in this base, without zeros in front."""
    found: str = DIGITS_AND_LETTERS[size % base]
    while size >= base:
        size //= base
        found = DIGITS_AND_LETTERS[size % base] + found
    return found
