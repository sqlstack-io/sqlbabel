"""Whether an answer depends on a number kept under NULL that nobody measured."""

from __future__ import annotations

from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import CHECKED_NULL, KEPT_UNDER_NULL, NULL_OR_ERROR
from scripts.form_progress.models import Requirement, SavedAnswers


def is_kept_unmeasured(*, requirement: Requirement, own: SavedAnswers) -> bool:
    """Only a cast that may fail on that number asks for it, and then it must have been 0."""
    return own.under_null != KEPT_UNDER_NULL and any(
        step.settings.get(CHECKED_NULL) == NULL_OR_ERROR for step in steps_of(requirement.asks)
    )
