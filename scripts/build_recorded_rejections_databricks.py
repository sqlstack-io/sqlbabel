"""Regenerate the Databricks converter's table of recorded compile-time rejections."""

from __future__ import annotations

from scripts.recorded_rejections_databricks.main.build import run_build


def main(argv: list[str] | None = None) -> int:
    """Write the table of calls Databricks rejects, from a verify run over the pinned cases."""
    return run_build(argv)


if __name__ == "__main__":
    raise SystemExit(main())
