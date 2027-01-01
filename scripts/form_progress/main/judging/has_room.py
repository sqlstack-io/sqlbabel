"""Which whole numbers another warehouse holds in the column that stands for a type."""

from __future__ import annotations

from scripts.form_progress.constants import SNOWFLAKE, WHOLE_COLUMN_BITS
from scripts.form_requirements._helpers.wholes import holds, whole_limits
from scripts.form_requirements.models import WholeType


def has_room(*, target: str, kind: WholeType, number: int) -> bool:
    """Whether `target` holds it in the next signed size, or else in the type's own digits."""
    if target != SNOWFLAKE and target not in WHOLE_COLUMN_BITS:
        return holds(kind=kind, number=number)
    smallest, largest = whole_limits(kind)
    for bits in WHOLE_COLUMN_BITS.get(target, ()):
        column: WholeType = WholeType(bits=bits, signed=True)
        if holds(kind=column, number=smallest) and holds(kind=column, number=largest):
            return holds(kind=column, number=number)
    return abs(number) < 10 ** len(str(largest))
