"""ClickHouse referee type aliases."""

from __future__ import annotations

type Row = dict[str, object]
type Entry = tuple[str, str, str, str]
