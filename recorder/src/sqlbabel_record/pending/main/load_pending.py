"""Load the pending case files `sqlbabel pending` wrote."""

from __future__ import annotations

from pathlib import Path

from sqlbabel_record.pending._helpers.parsing import is_case_file, parse_pending
from sqlbabel_record.recording.exceptions import RecorderError
from sqlbabel_record.recording.models import PendingCase


def load_pending(directory: Path) -> list[PendingCase]:
    """Every pending case in `directory`, sorted by case reference."""
    if not directory.is_dir():
        raise RecorderError(
            f"no pending directory at {directory}; run `sqlbabel pending` in the repository first"
        )
    cases: list[PendingCase] = [
        parse_pending(path) for path in sorted(directory.glob("*.json")) if is_case_file(path)
    ]
    return sorted(cases, key=lambda case: case.case_reference)
