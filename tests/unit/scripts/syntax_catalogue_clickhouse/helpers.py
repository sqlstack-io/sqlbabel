"""The committed ClickHouse root, its catalogued form ids, and an audit result for the review."""

from __future__ import annotations

import tomllib
from itertools import chain
from pathlib import Path

from scripts.syntax_catalogue_clickhouse.constants import CATALOGUE_DIR
from scripts.syntax_catalogue_clickhouse.models import AuditResult

ROOT: Path = Path(__file__).parents[4] / "coverage" / "syntax-clickhouse"


def result_missing(keywords: tuple[str, ...]) -> AuditResult:
    """An audit result whose only finding is the given uncatalogued keywords."""
    return AuditResult(
        missing_keywords=list(keywords),
        missing_sequences=[],
        missing_operators=[],
        missing_privileges=[],
        missing_types=[],
        notation_blocks=[],
        keywords_checked=len(keywords),
        sequences_checked=0,
        operators_checked=0,
        privileges_checked=0,
        types_checked=0,
        lines_checked=0,
        blocks_checked=0,
    )


def catalogued_forms() -> set[str]:
    """Every form id the committed catalogue files hold."""
    files: list[Path] = sorted((ROOT / CATALOGUE_DIR).glob("*.toml"))
    rows: chain[dict[str, object]] = chain.from_iterable(
        tomllib.loads(path.read_text()).get("form", []) for path in files
    )
    return {str(form["id"]) for form in rows}
