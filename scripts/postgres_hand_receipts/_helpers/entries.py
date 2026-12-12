"""The reviewed list of hand statements, the cases written from it, and its sign-off."""

from __future__ import annotations

import hashlib
import tomllib
from pathlib import Path

from scripts.grammar_obligations._helpers.cases import canonical, digest
from scripts.postgres_hand_receipts.constants import (
    CAPTURE,
    ID_PATTERN,
    LINE_BREAK,
    POSTGRES_HAND,
    SETUP,
)
from scripts.postgres_hand_receipts.models import HandDialect
from scripts.postgres_receipts.types import Row


def read_entries(text: str) -> tuple[list[Row], list[str]]:
    """The listed statements, and a problem for each without a slug id, a one-line reason or SQL."""
    entries: list[Row] = list(tomllib.loads(text).get("statement", []))
    problems: list[str] = []
    seen: set[str] = set()
    for entry in entries:
        identifier: str = str(entry.get("id", ""))
        if not ID_PATTERN.match(identifier) or identifier in seen:
            problems.append(f"hand statement {identifier!r}: needs a distinct lower-case slug id")
        seen.add(identifier)
        reason: str = str(entry.get("reason", ""))
        if not reason.strip() or LINE_BREAK in reason:
            problems.append(f"hand statement {identifier}: needs a one-line reason")
        if not str(entry.get("sql", "")).strip():
            problems.append(f"hand statement {identifier}: needs SQL")
    return entries, problems


def hand_case(*, entry: Row, dialect: HandDialect = POSTGRES_HAND) -> Row:
    """The referee case of a hand statement: run in a rolled-back transaction, with no setup."""
    sql: str = str(entry["sql"])
    return {
        "capture": CAPTURE,
        "case_id": f"{dialect.case_prefix}{entry['id']}",
        "session": dialect.session,
        "session_sha256": digest(canonical(dialect.session)),
        "setup": SETUP,
        "setup_sha256": digest(canonical(SETUP)),
        "sql": sql,
        "sql_sha256": digest(sql),
    }


def cases_text(*, entries: list[Row], dialect: HandDialect = POSTGRES_HAND) -> str:
    """The hand cases file: one case per line, by case id."""
    cases: list[Row] = sorted(
        (hand_case(entry=entry, dialect=dialect) for entry in entries),
        key=lambda case: str(case["case_id"]),
    )
    return "".join(f"{canonical(case)}\n" for case in cases)


def signed(*, list_text: str, review: Path) -> bool:
    """Whether a reviewer signed off the list as it reads now."""
    if not review.exists():
        return False
    sha256: str = hashlib.sha256(list_text.encode()).hexdigest()
    signoffs: list[Row] = list(tomllib.loads(review.read_text(encoding="utf-8")).get("signoff", []))
    return any(signoff.get("sha256") == sha256 for signoff in signoffs)
