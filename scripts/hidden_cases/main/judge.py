"""The result of a sealed run."""

from __future__ import annotations

import hashlib
import json
from collections import Counter
from pathlib import Path
from typing import Any

from scripts.form_progress._helpers.read import read_answers
from scripts.form_progress._helpers.shown import show_requirements
from scripts.form_progress.constants import NOT_TESTED, WAREHOUSES
from scripts.form_progress.main.work_out import work_out
from scripts.form_progress.models import Progress, Shown
from scripts.hidden_cases._helpers.source import source_digest
from scripts.hidden_cases.constants import ATTEMPT, FAILED, PASSED, RESULT
from scripts.hidden_cases.exceptions import HiddenCasesError
from scripts.hidden_cases.models import Recorded, Sealed


def judge(
    *,
    root: Path,
    sealed: Sealed,
    head: str,
    answers: Path,
    program: Path,
    record: tuple[Recorded, ...],
) -> dict[str, str]:
    """The entry to add. Later code passes on old answers only by making the very same SQL."""
    if not record or not any(
        one.kind == ATTEMPT and one.sealed == sealed.digest and one.head == sealed.head
        for one in record
    ):
        raise HiddenCasesError("these cases were not sealed in the record before they ran")
    before: list[Recorded] = [
        one for one in record if one.kind == RESULT and one.sealed == sealed.digest
    ]
    if not before and head != sealed.head:
        raise HiddenCasesError(f"the first run must be on {sealed.head}")
    shown: tuple[Shown, ...] = show_requirements(program=program, requirements=sealed.requirements)
    progress: Progress = work_out(
        requirements=sealed.requirements,
        asked=sealed.rows,
        shown=shown,
        answers=read_answers(directory=answers),
    )
    made: str = _digest([[one.tree, one.unread, one.written] for one in shown])
    given: str = _digest([_file_digest(answers / f"{name}.json") for name in WAREHOUSES])
    counts: Counter[str] = Counter()
    for one in (*progress.readers.values(), *progress.directions.values()):
        counts.update(one)
    same: bool = not before or (before[0].made, before[0].answers) == (made, given)
    passed: bool = same and not progress.problems and not counts[NOT_TESTED]
    return {
        "kind": f'"{RESULT}"',
        "sealed": f'"{sealed.digest}"',
        "head": f'"{head}"',
        "outcome": f'"{PASSED if passed else FAILED}"',
        "problems": str(len(progress.problems)),
        "made": f'"{made}"',
        "answers": f'"{given}"',
        "source": f'"{source_digest(root=root, form=sealed.form)}"',
        "readers": _table(progress.readers),
        "directions": _table(progress.directions),
    }


def _digest(value: list[Any]) -> str:
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def _file_digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else ""


def _table(counts: dict[str, dict[str, int]]) -> str:
    rows: list[str] = []
    for name, one in counts.items():
        if one:
            shown: str = ", ".join(f"{word} = {count}" for word, count in sorted(one.items()))
            rows.append(f'"{name}" = {{ {shown} }}')
    return f"{{ {', '.join(rows)} }}"
