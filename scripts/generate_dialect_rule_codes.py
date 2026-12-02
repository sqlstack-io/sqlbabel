"""Direct wrapper for the dialect rule code registry writer."""

from __future__ import annotations

from scripts.dialect_rule_codes.main.generate import run_dialect_rule_codes


def main(argv: list[str] | None = None) -> int:
    """Write, or with --check verify, the PostgreSQL and SQLite rule codes in the registry."""
    return run_dialect_rule_codes(argv)


if __name__ == "__main__":
    raise SystemExit(main())
