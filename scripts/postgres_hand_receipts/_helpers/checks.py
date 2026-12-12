"""Whether each hand receipt records its listed case on the pinned engine, and the rule scan."""

from __future__ import annotations

import json
from collections.abc import Callable
from pathlib import Path

from scripts.postgres_hand_receipts.constants import (
    DECIDED_PHASES,
    EXIT_ACCEPTED,
    EXIT_REFUSED,
    POSTGRES_HAND,
)
from scripts.postgres_hand_receipts.models import HandDialect
from scripts.postgres_receipts.constants import ACCEPTED, INPUT_KEYS
from scripts.postgres_receipts.types import Row


def receipts_by_case(directory: Path) -> dict[str, Row]:
    """The receipts of the directory's JSON-lines files, by case id; none when it does not exist."""
    receipts: dict[str, Row] = {}
    for path in sorted(directory.glob("*.jsonl")):
        for line in path.read_text(encoding="utf-8").splitlines():
            if line.strip():
                row: Row = json.loads(line)
                receipts[str(row["case_id"])] = row
    return receipts


def receipt_problems(
    *, cases: list[Row], receipts: dict[str, Row], dialect: HandDialect = POSTGRES_HAND
) -> list[str]:
    """A problem per case lacking a pinned-engine result of its inputs, and per unlisted receipt."""
    engine: str = f"{dialect.title} {dialect.engine_version}"
    problems: list[str] = []
    listed: set[str] = set()
    for case in cases:
        case_id: str = str(case["case_id"])
        listed.add(case_id)
        receipt: Row | None = receipts.get(case_id)
        if receipt is None:
            problems.append(f"{case_id}: no receipt; record it on {engine}")
            continue
        if any(case[mine] != receipt.get(theirs) for mine, theirs in INPUT_KEYS):
            problems.append(f"{case_id}: the receipt records other SQL, setup, session or capture")
        pinned: tuple[str, str] = (dialect.engine, dialect.engine_version)
        if (receipt.get("engine"), receipt.get("engine_version")) != pinned:
            problems.append(f"{case_id}: not recorded on {engine}")
        image: str | None = dialect.image_sha256
        if image is not None and receipt.get("engine_image_sha256") != image:
            problems.append(f"{case_id}: not recorded on the pinned image")
        if receipt.get("phase") not in DECIDED_PHASES or not receipt.get("outcome"):
            problems.append(f"{case_id}: the receipt records no result")
    problems.extend(
        f"{case_id}: a receipt no listed statement asks for"
        for case_id in sorted(set(receipts) - listed)
    )
    return problems


def scan(
    *,
    cases: list[Row],
    receipts: dict[str, Row],
    check: Callable[[str], int],
    dialect: HandDialect = POSTGRES_HAND,
) -> tuple[list[str], dict[str, tuple[int, int]]]:
    """Per-phase counts of `check` refusals, and a problem per refused accepted or odd exit."""
    problems: list[str] = []
    figures: dict[str, tuple[int, int]] = {}
    for case in cases:
        phase: str = str(receipts[str(case["case_id"])]["phase"])
        code: int = check(str(case["sql"]))
        if code not in (EXIT_ACCEPTED, EXIT_REFUSED):
            problems.append(f"{case['case_id']}: check exited {code}")
        elif phase == ACCEPTED and code == EXIT_REFUSED:
            problems.append(
                f"{case['case_id']}: {dialect.title} {dialect.engine_version} accepted it,"
                " but check refuses it"
            )
        total, refused = figures.get(phase, (0, 0))
        figures[phase] = (total + 1, refused + int(code == EXIT_REFUSED))
    return problems, figures
