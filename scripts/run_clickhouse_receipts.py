"""Record ClickHouse 26.1.12.23 syntax receipts, or compare two runs."""

from __future__ import annotations

from scripts.clickhouse_receipts.main.run import run_referee


def main(argv: list[str] | None = None) -> int:
    """Run the ClickHouse referee."""
    return run_referee(argv)


if __name__ == "__main__":
    raise SystemExit(main())
