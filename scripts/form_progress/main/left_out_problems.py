"""Whether the readers refuse what a form says it leaves out."""

from __future__ import annotations

from scripts.form_progress.constants import REFUSALS
from scripts.form_progress.models import LeftOutExample, NotCovered, Shown


def left_out_problems(
    *,
    name: str,
    not_covered: NotCovered,
    examples: tuple[LeftOutExample, ...],
    shown: tuple[Shown, ...],
) -> list[str]:
    """Columns left out without an example, examples of nothing left out, and SQL read or not."""
    claims: set[str] = {one.claim for one in examples if one.is_refused}
    problems: list[str] = [
        f"{name}: no SQL shows that this is refused: {claim}"
        for claim in not_covered.columns
        if claim not in claims
    ]
    problems += [
        f"{name}: there is SQL for something not left out: {claim}"
        for claim in sorted(claims - not_covered.columns.keys() - not_covered.features.keys())
    ]
    for example, one in zip(examples, shown, strict=True):
        said: str = f"{name}: {example.warehouse}: {example.sql} on {example.columns}"
        if not example.is_refused:
            if one.tree is None:
                problems.append(f"{said} must be read: {one.unread}")
        elif one.tree is not None:
            problems.append(f"{said} is read, but left out: {example.claim}")
        elif one.unread not in REFUSALS:
            problems.append(f"{said} must be refused by the reader itself: {one.unread}")
    return problems
