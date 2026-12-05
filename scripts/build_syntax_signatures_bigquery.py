"""Write the BigQuery catalogue's documented argument types from the pinned GoogleSQL sources."""

from __future__ import annotations

from scripts.syntax_obligations_bigquery.main.signatures import run_signatures


def main(argv: list[str] | None = None) -> int:
    """Run the signature build."""
    return run_signatures(argv)


if __name__ == "__main__":
    raise SystemExit(main())
