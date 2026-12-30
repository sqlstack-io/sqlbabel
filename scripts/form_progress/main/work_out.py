"""One form's readers and directions."""

from __future__ import annotations

from collections import Counter
from itertools import product

from scripts.form_progress._helpers.compare import direction_outcome
from scripts.form_progress._helpers.trees import is_expected
from scripts.form_progress.constants import NOT_READ, NOT_TESTED, READ, WAREHOUSES, WRONG
from scripts.form_progress.main.required_rows import required_rows
from scripts.form_progress.models import AnswerFile, Progress, Requirement, SavedAnswers, Shown
from scripts.form_progress.types import Row


def work_out(
    *,
    requirements: tuple[Requirement, ...],
    shown: tuple[Shown, ...],
    answers: dict[str, AnswerFile],
) -> Progress:
    """Every requirement through its reader and to every warehouse, its own included."""
    readers: dict[str, Counter[str]] = {warehouse: Counter() for warehouse in WAREHOUSES}
    directions: dict[str, Counter[str]] = {
        f"{source} to {target}": Counter() for source, target in product(WAREHOUSES, repeat=2)
    }
    problems: list[str] = []
    for requirement, one in zip(requirements, shown, strict=True):
        source: str = requirement.warehouse
        where: str = f"{source}: {requirement.sql} on {_types(requirement)}"
        rows: tuple[Row, ...] = required_rows(requirement)
        own: SavedAnswers | None = answers[source].saved.get(
            (requirement.sql, tuple(requirement.columns.items()))
        )
        if own and own.answer_type != requirement.answer_type:
            problems.append(f"{where}: the warehouse's own type is {own.answer_type}")
        outcome: str = _reader_outcome(requirement=requirement, shown=one, own=own, rows=rows)
        readers[source][outcome] += 1
        if outcome == WRONG:
            problems.append(f"{where}: read as {one.tree}")
        for target in WAREHOUSES:
            result: str = direction_outcome(
                requirement=requirement,
                shown=one,
                target=target,
                own=own,
                saved=answers[target],
            )
            directions[f"{source} to {target}"][result] += 1
            if result == WRONG:
                problems.append(f"{where}: a wrong answer on {target}")
    return Progress(
        readers={name: dict(counts) for name, counts in readers.items()},
        directions={name: dict(counts) for name, counts in directions.items()},
        problems=tuple(problems),
    )


def _reader_outcome(
    *, requirement: Requirement, shown: Shown, own: SavedAnswers | None, rows: tuple[Row, ...]
) -> str:
    if shown.tree is None:
        return NOT_READ
    if not is_expected(tree=shown.tree, requirement=requirement):
        return WRONG
    return READ if own and set(rows) <= own.answers.keys() else NOT_TESTED


def _types(requirement: Requirement) -> str:
    return ", ".join(
        f"{name} ({kind.precision},{kind.scale})" for name, kind in requirement.columns.items()
    )
