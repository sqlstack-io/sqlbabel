"""A form's hidden cases, on the code checked out."""

from __future__ import annotations

from pathlib import Path

from scripts.hidden_cases._helpers.record import read_record
from scripts.hidden_cases._helpers.source import source_digest
from scripts.hidden_cases.constants import NONE, UNAVAILABLE
from scripts.hidden_cases.exceptions import HiddenCasesError
from scripts.hidden_cases.main.standing import standing
from scripts.hidden_cases.models import Recorded


def where_it_stands(*, root: Path, form: str) -> str:
    """A copy without Git history cannot tell, which is not a failure and never a pass."""
    record: tuple[Recorded, ...] = read_record(root=root, form=form)
    if not record:
        return NONE
    try:
        return standing(record=record, source=source_digest(root=root, form=form))
    except HiddenCasesError:
        return UNAVAILABLE
