"""The `cases` and `check` commands' phases: write the cases, check the receipts, scan them."""

from __future__ import annotations

from collections.abc import Callable
from pathlib import Path

from scripts.postgres_hand_receipts._helpers.checks import (
    receipt_problems,
    receipts_by_case,
    scan,
)
from scripts.postgres_hand_receipts._helpers.entries import cases_text, hand_case
from scripts.postgres_hand_receipts.constants import CASES_FILE, RECEIPTS_DIR
from scripts.postgres_hand_receipts.models import HandDialect
from scripts.postgres_receipts.types import Row


def write_cases(*, entries: list[Row], problems: list[str], out: Path, dialect: HandDialect) -> int:
    """Write the referee cases of a well-formed list."""
    if problems:
        print("\n".join(problems))
        return 1
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(cases_text(entries=entries, dialect=dialect), encoding="utf-8")
    return 0


def recorded_problems(*, entries: list[Row], hand: Path, dialect: HandDialect) -> list[str]:
    """A problem when the recorded cases differ from the list or a receipt lacks a result."""
    problems: list[str] = []
    cases_path: Path = hand / CASES_FILE
    written: str = cases_text(entries=entries, dialect=dialect)
    if not cases_path.exists() or cases_path.read_text(encoding="utf-8") != written:
        problems.append(
            f"{cases_path}: differs from {dialect.list_path};"
            " write it with `cases` and record it again"
        )
    cases: list[Row] = [hand_case(entry=entry, dialect=dialect) for entry in entries]
    receipts: dict[str, Row] = receipts_by_case(hand / RECEIPTS_DIR)
    return problems + receipt_problems(cases=cases, receipts=receipts, dialect=dialect)


def scan_signed(
    *, entries: list[Row], hand: Path, check: Callable[[str], int], dialect: HandDialect
) -> int:
    """Scan the signed hand receipts with `check`; fail on a refused accepted statement."""
    found, figures = scan(
        cases=[hand_case(entry=entry, dialect=dialect) for entry in entries],
        receipts=receipts_by_case(hand / RECEIPTS_DIR),
        check=check,
        dialect=dialect,
    )
    for phase, (total, refused) in sorted(figures.items()):
        print(f"hand receipts: check refuses {refused} of {total} {phase}")
    print("\n".join(found))
    return 1 if found else 0
