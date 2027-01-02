"""One form's readers and directions."""

from __future__ import annotations

from collections import Counter
from itertools import product

from scripts.form_progress._helpers.compare import direction_outcome
from scripts.form_progress._helpers.shown import has_bare_field
from scripts.form_progress._helpers.steps import shape_of
from scripts.form_progress._helpers.trees import is_expected
from scripts.form_progress.constants import (
    DUCKDB,
    NOT_READ,
    NOT_TESTED,
    READ,
    WAREHOUSES,
    WRONG,
)
from scripts.form_progress.main.casts.is_kept_unmeasured import is_kept_unmeasured
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import AnswerFile, Progress, Requirement, SavedAnswers, Shown
from scripts.form_progress.types import Row


def work_out(
    *,
    requirements: tuple[Requirement, ...],
    asked: tuple[tuple[Row, ...], ...],
    shown: tuple[Shown, ...],
    answers: dict[str, AnswerFile],
) -> Progress:
    """Every requirement, on the rows it is asked on, to every warehouse, its own included."""
    readers: dict[str, Counter[str]] = {warehouse: Counter() for warehouse in WAREHOUSES}
    directions: dict[str, Counter[str]] = {
        f"{source} to {target}": Counter() for source, target in product(WAREHOUSES, repeat=2)
    }
    problems: list[str] = []
    longest_sql: int = 0
    for requirement, rows, one in zip(requirements, asked, shown, strict=True):
        source: str = requirement.warehouse
        where: str = f"{source}: {requirement.sql} on {_types(requirement)}"
        own: SavedAnswers | None = answers[source].saved.get(
            (requirement.sql, tuple(requirement.columns.items()))
        )
        if own and own.answer_type != requirement.answer_type:
            problems.append(f"{where}: the warehouse's own type is {own.answer_type}")
        if own and is_kept_unmeasured(requirement=requirement, own=own):
            problems.append(f"{where}: kept under NULL there is {own.under_null}")
        outcome: str = _reader_outcome(requirement=requirement, shown=one, own=own, rows=rows)
        readers[source][outcome] += 1
        if outcome == WRONG:
            problems.append(f"{where}: read as {one.tree}")
        if has_bare_field(one.written.get(DUCKDB, {}).get("sql") or ""):
            problems.append(f"{where}: DuckDB can read a field there as a column")
        for target in WAREHOUSES:
            if target != source:
                written: str = one.written.get(target, {}).get("sql") or ""
                longest_sql = max(longest_sql, len(written))
            result: str = direction_outcome(
                requirement=requirement,
                rows=rows,
                shown=one,
                target=target,
                answers=answers,
            )
            directions[f"{source} to {target}"][result] += 1
            if result == WRONG:
                problems.append(f"{where}: a wrong answer on {target}")
    return Progress(
        readers={name: dict(counts) for name, counts in readers.items()},
        directions={name: dict(counts) for name, counts in directions.items()},
        longest_sql=longest_sql,
        problems=tuple(problems),
    )


def _reader_outcome(
    *, requirement: Requirement, shown: Shown, own: SavedAnswers | None, rows: tuple[Row, ...]
) -> str:
    if shown.tree is None:
        return NOT_READ
    if not is_expected(tree=shown.tree, requirement=requirement):
        return WRONG
    if own is None or not set(rows) <= own.answers.keys():
        return NOT_TESTED
    if any(
        not is_true_to_tree(requirement=requirement, row=row, own=own.answers[row], rows=rows)
        for row in rows
    ):
        return WRONG
    return READ


def _types(requirement: Requirement) -> str:
    return ", ".join(
        f"{name} {shape if isinstance(shape := shape_of(kind), str) else tuple(shape)}"
        for name, kind in requirement.columns.items()
    )
