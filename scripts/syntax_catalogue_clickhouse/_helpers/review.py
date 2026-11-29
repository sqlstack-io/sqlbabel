"""Compare the omission audit with its reviewed audit.toml and summarise what it checked."""

from __future__ import annotations

import hashlib
from pathlib import Path

from scripts.syntax_catalogue_clickhouse._helpers.fetch import clickhouse_files
from scripts.syntax_catalogue_clickhouse.constants import (
    CLICKHOUSE_DIR,
    DATA_TYPES_DIR,
    DATA_TYPES_KEY,
    REVIEW_CATEGORIES,
    REVIEW_TABLES,
    SOURCE_FILES,
)
from scripts.syntax_catalogue_clickhouse.models import AuditResult
from scripts.syntax_catalogue_clickhouse.types import Review, Row


def hash_key(name: str) -> str:
    """The review key of one source file: `src/Parsers/Lexer.h` as `Lexer_h_sha256`."""
    return Path(name).name.replace(".", "_") + "_sha256"


def source_hashes(*, cache: Path, record: Row) -> dict[str, str]:
    """The review keys: SHA-256 of each listed source file and of the data type sources."""
    hashes: dict[str, str] = {
        hash_key(name): hashlib.sha256((cache / CLICKHOUSE_DIR / name).read_bytes()).hexdigest()
        for name in SOURCE_FILES
    }
    listing: str = "".join(
        f"{digest}  {name}\n"
        for name, digest in sorted(clickhouse_files(record).items())
        if name.startswith(DATA_TYPES_DIR + "/")
    )
    hashes[DATA_TYPES_KEY] = hashlib.sha256(listing.encode()).hexdigest()
    return hashes


def rows(*, review: Review, table: str) -> list[dict[str, object]]:
    """A review table's rows, or none."""
    found: object = review.get(table, [])
    return [row for row in found if isinstance(row, dict)] if isinstance(found, list) else []


def current_items(result: AuditResult) -> dict[str, set[str]]:
    """Each review table with the items the audit reports for it."""
    return {
        "keyword": set(result.missing_keywords),
        "sequence": set(result.missing_sequences),
        "operator": set(result.missing_operators),
        "privilege": set(result.missing_privileges),
        "type": set(result.missing_types),
        "block": set(result.notation_blocks),
    }


def problems_of(*, result: AuditResult, review: Review, hashes: dict[str, str]) -> list[str]:
    """Stale hashes, unreviewed items, reviews naming nothing current, and bad reasons."""
    problems: list[str] = [
        f"{key} is {review.get(key)!r}, the pinned source is {value}"
        for key, value in hashes.items()
        if review.get(key) != value
    ]
    for table, current in current_items(result).items():
        key: str = REVIEW_TABLES[table]
        table_rows: list[dict[str, object]] = rows(review=review, table=table)
        reviewed: set[str] = {str(row[key]) for row in table_rows}
        problems += [f"unreviewed {table}: {item}" for item in sorted(current - reviewed)]
        problems += [
            f"{table} review names nothing current: {item}" for item in sorted(reviewed - current)
        ]
        problems += [
            f"{table} review of {row[key]}: reason must start with one of "
            f"{sorted(REVIEW_CATEGORIES)}"
            for row in table_rows
            if str(row.get("reason", "")).split(":", 1)[0] not in REVIEW_CATEGORIES
        ]
    return problems


def audit_summary(*, result: AuditResult, problems: list[str]) -> dict[str, object]:
    """The counts the audit prints."""
    return {
        "keywords": result.keywords_checked,
        "keywords_not_catalogued": len(result.missing_keywords),
        "system_sequences": result.sequences_checked,
        "system_sequences_not_catalogued": len(result.missing_sequences),
        "operators": result.operators_checked,
        "operators_not_catalogued": len(result.missing_operators),
        "privileges": result.privileges_checked,
        "privileges_not_on_grant_page": len(result.missing_privileges),
        "type_names": result.types_checked,
        "type_names_not_catalogued": len(result.missing_types),
        "catalogue_lines": result.lines_checked,
        "other_blocks": result.blocks_checked,
        "notation_blocks": len(result.notation_blocks),
        "problems": len(problems),
    }
