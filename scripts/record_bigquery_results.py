"""Record pending BigQuery translation cases into a journal for `sqlbabel import-bigquery`."""

from __future__ import annotations

from scripts.bigquery_results.main.run import run_recorder


def main(argv: list[str] | None = None) -> int:
    """Run the BigQuery result recorder."""
    return run_recorder(argv)


if __name__ == "__main__":
    raise SystemExit(main())
