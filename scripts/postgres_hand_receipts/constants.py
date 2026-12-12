"""Where the PostgreSQL and SQLite hand receipts live, and what a receipt must carry to count."""

from __future__ import annotations

import re
from pathlib import Path

from scripts.postgres_hand_receipts.models import HandDialect
from scripts.postgres_receipts.constants import (
    ACCEPTED,
    CAPTURE_ROLLED_BACK,
    ENGINE_VERSION,
    IMAGE_DIGEST,
    RUNTIME_ERROR,
    SEMANTIC_ERROR,
    SYNTAX_ERROR,
    UNSUPPORTED_FEATURE,
)
from scripts.sqlite_receipts.constants import ENGINE as SQLITE_ENGINE
from scripts.sqlite_receipts.constants import ENGINE_VERSION as SQLITE_ENGINE_VERSION
from scripts.syntax_obligations_postgres.constants import SESSION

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
CHECK_ARGUMENTS: tuple[str, ...] = ("check", "--dialect")
CHECK_TIMEOUT_SECONDS: int = 60
EXIT_ACCEPTED: int = 0
EXIT_REFUSED: int = 1
COMMAND_CASES: str = "cases"
COMMAND_CHECK: str = "check"
POSTGRES_HAND: HandDialect = HandDialect(
    name=ENGINE,
    title="PostgreSQL",
    engine=ENGINE,
    engine_version=ENGINE_VERSION,
    image_sha256=IMAGE_SHA256,
    list_path=LIST_PATH,
    review_path=REVIEW_PATH,
    case_prefix=CASE_PREFIX,
    session=SESSION,
)
SQLITE_HAND: HandDialect = HandDialect(
    name=SQLITE_ENGINE,
    title="SQLite",
    engine=SQLITE_ENGINE,
    engine_version=SQLITE_ENGINE_VERSION,
    image_sha256=None,
    list_path=Path("coverage/syntax-sqlite/hand-receipts.toml"),
    review_path=Path("coverage/syntax-sqlite/hand-receipts-review.toml"),
    case_prefix="sl.hand.",
    session={},
)
HAND_DIALECTS: dict[str, HandDialect] = {
    dialect.name: dialect for dialect in (POSTGRES_HAND, SQLITE_HAND)
}
