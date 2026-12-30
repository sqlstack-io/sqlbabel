"""A form's hidden cases, on the code checked out."""

from __future__ import annotations

from pathlib import Path

from scripts.hidden_cases._helpers.record import read_record
from scripts.hidden_cases._helpers.source import source_digest
from scripts.hidden_cases.main.standing import standing


def where_it_stands(*, root: Path, form: str) -> str:
    """Shown and never failed on, so other work does not wait for hidden cases to run again."""
    return standing(
        record=read_record(root=root, form=form), source=source_digest(root=root, form=form)
    )
