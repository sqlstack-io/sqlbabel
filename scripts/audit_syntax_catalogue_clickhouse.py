"""Audit the ClickHouse syntax catalogue against the pinned ClickHouse sources."""

from __future__ import annotations

from scripts.syntax_catalogue_clickhouse.main.audit import run_audit


def main(argv: list[str] | None = None) -> int:
    """Run the audit."""
    return run_audit(argv)


if __name__ == "__main__":
    raise SystemExit(main())
