"""Record PostgreSQL 18.6 syntax receipts, or compare two sets of receipts."""

from __future__ import annotations

from scripts.postgres_receipts.main.run import run_referee


def main(argv: list[str] | None = None) -> int:
    """Run the PostgreSQL referee."""
    return run_referee(argv)


if __name__ == "__main__":
    raise SystemExit(main())
