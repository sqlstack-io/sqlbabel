"""Errors raised while building or auditing the ClickHouse syntax catalogue."""

from __future__ import annotations


class ClickHouseCatalogueError(ValueError):
    """A pinned page, source file or reviewed row that cannot be read consistently."""
