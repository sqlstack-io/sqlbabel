"""The result of a sealed run."""

from __future__ import annotations

from collections import Counter
from pathlib import Path

from scripts.form_progress._helpers.read import read_answers
from scripts.form_progress.constants import NOT_TESTED, READ
from scripts.form_progress.main.progress.work_out import work_out
from scripts.form_progress.models import Progress, Shown
from scripts.hidden_cases._helpers.digest import answers_digest, made_digest
from scripts.hidden_cases.constants import ATTEMPT, FAILED, PASSED, RESULT
from scripts.hidden_cases.exceptions import HiddenCasesError
from scripts.hidden_cases.models import Code, Recorded, Sealed


def judge(
    *,
    sealed: Sealed,
    code: Code,
    shown: tuple[Shown, ...],
    answers: Path,
    record: tuple[Recorded, ...],
) -> dict[str, str]:
    """The entry to add. Later code passes on old answers only by making the very same SQL."""
    attempts: list[Recorded] = [one for one in record if one.kind == ATTEMPT]
    if not attempts or attempts[-1].sealed != sealed.digest:
        raise HiddenCasesError("these cases are not the last ones sealed in the record")
    if not sealed.requirements or not all(sealed.rows):
        raise HiddenCasesError("no cases, or a case with no rows, proves nothing")
    before: list[Recorded] = [
        one for one in record if one.kind == RESULT and one.sealed == sealed.digest
    ]
    if not before and code.source != attempts[-1].source:
        raise HiddenCasesError(f"the first run must be on the code of {attempts[-1].head}")
    progress: Progress = work_out(
        requirements=sealed.requirements,
        asked=sealed.rows,
        shown=shown,
        answers=read_answers(directory=answers),
    )
    made: str = made_digest(shown)
    given: str = answers_digest(answers)
    readers: Counter[str] = Counter()
    directions: Counter[str] = Counter()
    for one in progress.readers.values():
        readers.update(one)
    for one in progress.directions.values():
        directions.update(one)
    proven: bool = readers[READ] == len(sealed.requirements) and not directions[NOT_TESTED]
    same: bool = not before or (before[0].made, before[0].answers) == (made, given)
    passed: bool = same and proven and not progress.problems
    return {
        "kind": f'"{RESULT}"',
        "sealed": f'"{sealed.digest}"',
        "head": f'"{code.head}"',
        "outcome": f'"{PASSED if passed else FAILED}"',
        "problems": str(len(progress.problems)),
        "made": f'"{made}"',
        "answers": f'"{given}"',
        "source": f'"{code.source}"',
        "readers": _table(progress.readers),
        "directions": _table(progress.directions),
    }


def _table(counts: dict[str, dict[str, int]]) -> str:
    rows: list[str] = []
    for name, one in counts.items():
        if one:
            shown: str = ", ".join(f"{word} = {count}" for word, count in sorted(one.items()))
            rows.append(f'"{name}" = {{ {shown} }}')
    return f"{{ {', '.join(rows)} }}"
