"""Reviewed inputs of the catalogue: hand forms, page dispositions, readings, blocks and clouds."""

from __future__ import annotations

import tomllib
from pathlib import Path
from typing import cast

from scripts.syntax_catalogue_clickhouse.constants import (
    BLOCK_READS,
    HAND_BASES,
    HAND_BLOCK_KEYS,
    HAND_CLOUD_KEYS,
    HAND_FORM_KEYS,
    HAND_KINDS,
    HAND_PAGE_KEYS,
    HAND_READING_KEYS,
    PAGE_DISPOSITIONS,
)
from scripts.syntax_catalogue_clickhouse.exceptions import ClickHouseCatalogueError
from scripts.syntax_catalogue_clickhouse.models import (
    Hand,
    HandBlock,
    HandCloud,
    HandForm,
    HandPage,
    HandReading,
)
from scripts.syntax_catalogue_clickhouse.types import Row


def _checked(*, table: str, row: Row, keys: frozenset[str]) -> Row:
    """The row, or a stop when it carries a key the table does not have."""
    unknown: set[str] = set(row) - keys
    if unknown:
        raise ClickHouseCatalogueError(f"hand.toml [[{table}]]: unknown keys {sorted(unknown)}")
    return row


def _lines(value: object) -> tuple[str, ...]:
    """A hand row's list of grammar lines."""
    return tuple(str(line) for line in cast(list[object], value))


def _form(row: Row) -> HandForm:
    """One [[form]] row."""
    _checked(table="form", row=row, keys=HAND_FORM_KEYS)
    if row["kind"] not in HAND_KINDS or row["basis"] not in HAND_BASES:
        raise ClickHouseCatalogueError(f"hand form {row['label']}: kind or basis unknown")
    return HandForm(
        page=str(row["page"]),
        anchor=str(row["anchor"]),
        kind=str(row["kind"]),
        label=str(row["label"]),
        grammars=_lines(row["grammar"]),
        basis=str(row["basis"]),
        page_sha256=str(row["page_sha256"]),
    )


def _page(row: Row) -> HandPage:
    """One [[page]] row."""
    _checked(table="page", row=row, keys=HAND_PAGE_KEYS)
    if row["status"] not in PAGE_DISPOSITIONS:
        raise ClickHouseCatalogueError(f"hand page {row['page']}: status {row['status']}")
    return HandPage(
        page=str(row["page"]),
        status=str(row["status"]),
        reason=str(row["reason"]),
        page_sha256=str(row["page_sha256"]),
    )


def _block(row: Row) -> HandBlock:
    """One [[block]] row."""
    _checked(table="block", row=row, keys=HAND_BLOCK_KEYS)
    if row["read"] not in BLOCK_READS:
        raise ClickHouseCatalogueError(f"hand block {row['block']}: read {row['read']}")
    return HandBlock(block=str(row["block"]), read=str(row["read"]), reason=str(row["reason"]))


def load_hand(path: Path) -> Hand:
    """hand.toml's rows; an unknown key, kind, basis or status stops the build."""
    data: dict[str, list[Row]] = tomllib.loads(path.read_text()) if path.exists() else {}
    readings: list[HandReading] = [
        HandReading(
            page=str(row["page"]),
            written=str(row["written"]),
            read=_lines(row["read"]),
            reason=str(row["reason"]),
        )
        for row in data.get("reading", [])
        if _checked(table="reading", row=row, keys=HAND_READING_KEYS)
    ]
    clouds: list[HandCloud] = [
        HandCloud(form=str(row["form"]), basis=str(row["basis"]), reason=str(row["reason"]))
        for row in data.get("cloud", [])
        if _checked(table="cloud", row=row, keys=HAND_CLOUD_KEYS)
    ]
    return Hand(
        forms=[_form(row) for row in data.get("form", [])],
        pages=[_page(row) for row in data.get("page", [])],
        readings=readings,
        blocks=[_block(row) for row in data.get("block", [])],
        clouds=clouds,
    )
