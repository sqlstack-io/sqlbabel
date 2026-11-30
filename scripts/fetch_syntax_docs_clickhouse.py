"""Fetch the pinned ClickHouse SQL reference, parser sources and function rows."""

from __future__ import annotations

from scripts.syntax_catalogue_clickhouse.main.fetch import run_fetch


def main(argv: list[str] | None = None) -> int:
    """Run the fetch."""
    return run_fetch(argv)


if __name__ == "__main__":
    raise SystemExit(main())
