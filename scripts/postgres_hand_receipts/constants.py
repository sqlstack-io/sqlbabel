"""Where the PostgreSQL hand receipts live, and what a receipt must carry to count."""

from __future__ import annotations

import re
from pathlib import Path

from scripts.postgres_receipts.constants import (
    ACCEPTED,
    CAPTURE_ROLLED_BACK,
    IMAGE_DIGEST,
    RUNTIME_ERROR,
    SEMANTIC_ERROR,
    SYNTAX_ERROR,
    UNSUPPORTED_FEATURE,
)

LIST_PATH: Path = Path("coverage/syntax-postgres/hand-receipts.toml")
REVIEW_PATH: Path = Path("coverage/syntax-postgres/hand-receipts-review.toml")
HAND_DIR: str = "hand"
CASES_FILE: str = "cases.jsonl"
RECEIPTS_DIR: str = "receipts"
CASE_PREFIX: str = "pg.hand."
CAPTURE: str = CAPTURE_ROLLED_BACK
SETUP: list[str] = []
ENGINE: str = "postgres"
IMAGE_SHA256: str = IMAGE_DIGEST.removeprefix("sha256:")
DECIDED_PHASES: frozenset[str] = frozenset(
    {ACCEPTED, SYNTAX_ERROR, SEMANTIC_ERROR, RUNTIME_ERROR, UNSUPPORTED_FEATURE}
)
LINE_BREAK: str = "\n"
ID_PATTERN: re.Pattern[str] = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
CHECK_ARGUMENTS: tuple[str, ...] = ("check", "--dialect", "postgres")
CHECK_TIMEOUT_SECONDS: int = 60
EXIT_ACCEPTED: int = 0
EXIT_REFUSED: int = 1
COMMAND_CASES: str = "cases"
COMMAND_CHECK: str = "check"
