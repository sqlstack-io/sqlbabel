"""Check the DuckDB examples cited by Databricks refusals."""

from scripts.duckdb_databricks.main.check import check_controls


def main() -> None:
    """Compare each refusal with its reviewed reason."""
    check_controls()


if __name__ == "__main__":
    main()
