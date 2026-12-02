"""Whether each hand receipt records its listed case on 18.6, and the rule scan over them."""

from __future__ import annotations

import json
from collections.abc import Callable
from pathlib import Path

from scripts.postgres_hand_receipts.constants import (
    DECIDED_PHASES,
    ENGINE,
    EXIT_ACCEPTED,
    EXIT_REFUSED,
    IMAGE_SHA256,
)
from scripts.postgres_receipts.constants import ACCEPTED, ENGINE_VERSION, INPUT_KEYS
from scripts.postgres_receipts.types import Row


def receipts_by_case(directory: Path) -> dict[str, Row]:
    """The receipts of the directory's JSON-lines files, by case id; none when it does not exist."""
    rows: list[Row] = [
        json.loads(line)
        for path in sorted(directory.glob("*.jsonl"))
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
    return {str(row["case_id"]): row for row in rows}


def receipt_problems(cases: list[Row], receipts: dict[str, Row]) -> list[str]:
    """A problem per case lacking an 18.6 result of its own inputs, and per unlisted receipt."""
    problems: list[str] = []
    listed: set[str] = set()
    for case in cases:
        case_id: str = str(case["case_id"])
        listed.add(case_id)
        receipt: Row | None = receipts.get(case_id)
        if receipt is None:
            problems.append(f"{case_id}: no receipt; record it on PostgreSQL {ENGINE_VERSION}")
            continue
        if any(case[mine] != receipt.get(theirs) for mine, theirs in INPUT_KEYS):
            problems.append(f"{case_id}: the receipt records other SQL, setup, session or capture")
        if (receipt.get("engine"), receipt.get("engine_version")) != (ENGINE, ENGINE_VERSION):
            problems.append(f"{case_id}: not recorded on PostgreSQL {ENGINE_VERSION}")
        if receipt.get("engine_image_sha256") != IMAGE_SHA256:
            problems.append(f"{case_id}: not recorded on the pinned image")
        if receipt.get("phase") not in DECIDED_PHASES or not receipt.get("outcome"):
            problems.append(f"{case_id}: the receipt records no result")
    problems.extend(
        f"{case_id}: a receipt no listed statement asks for"
        for case_id in sorted(set(receipts) - listed)
    )
    return problems


def scan(
    cases: list[Row],
    receipts: dict[str, Row],
    check: Callable[[str], int],
) -> tuple[list[str], dict[str, tuple[int, int]]]:
    """`check` on each case's SQL: a problem where it refuses what 18.6 accepted or exits otherwise.

    Also, per phase, how many receipts there are and how many `check` refuses.
    """
    problems: list[str] = []
    figures: dict[str, tuple[int, int]] = {}
    for case in cases:
        phase: str = str(receipts[str(case["case_id"])]["phase"])
        code: int = check(str(case["sql"]))
        if code not in (EXIT_ACCEPTED, EXIT_REFUSED):
            problems.append(f"{case['case_id']}: check exited {code}")
        elif phase == ACCEPTED and code == EXIT_REFUSED:
            problems.append(
                f"{case['case_id']}: PostgreSQL {ENGINE_VERSION} accepted it, but check refuses it"
            )
        total, refused = figures.get(phase, (0, 0))
        figures[phase] = (total + 1, refused + int(code == EXIT_REFUSED))
    return problems, figures
