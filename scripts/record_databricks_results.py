"""Record pending Databricks cases into a journal for `sqlbabel import-databricks`."""

from __future__ import annotations

from scripts.databricks_results.main.run import run_recorder


def main(argv: list[str] | None = None) -> int:
    """Run the Databricks result recorder."""
    return run_recorder(argv)


if __name__ == "__main__":
    raise SystemExit(main())
