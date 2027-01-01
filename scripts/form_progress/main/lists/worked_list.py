"""What an operation on a list of numbers gives."""

from __future__ import annotations

from scripts.form_progress.constants import LIST_LENGTH
from scripts.form_progress.main.lists.worked_length import worked_length
from scripts.form_progress.main.lists.worked_product import worked_product
from scripts.form_progress.models import Step, WorkedFloat
from scripts.form_progress.types import Values


def worked_list(*, step: Step, values: Values) -> WorkedFloat:
    """The length or the product of the list in the step's only column."""
    if step.operation == LIST_LENGTH:
        return worked_length(step=step, values=values)
    return worked_product(step=step, values=values)
