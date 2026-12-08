"""Write the characters whose BigQuery UPPER or LOWER differs from DuckDB's."""

from __future__ import annotations

from scripts.bigquery_case_sets.main.build import run_build


def main(argv: list[str] | None = None) -> int:
    """Run the case-set build."""
    return run_build(argv)


if __name__ == "__main__":
    raise SystemExit(main())
