"""Write the Databricks recorded-rejection table from a verify run, or with --check compare it."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from scripts.recorded_rejections_databricks._helpers.calls import recorded_calls, table_text
from scripts.recorded_rejections_databricks.constants import DEFAULT_TABLE


def run_build(argv: list[str] | None = None) -> int:
    """Write the table, or with --check fail when the committed one differs from the build."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("verify", type=Path, help="`sqlbabel verify --format json` output")
    parser.add_argument("--table", type=Path, default=DEFAULT_TABLE)
    parser.add_argument(
        "--check", action="store_true", help="write nothing; fail when the committed table differs"
    )
    arguments: argparse.Namespace = parser.parse_args(argv)
    calls: list[str] = recorded_calls(json.loads(arguments.verify.read_text()))
    text: str = table_text(calls)
    if arguments.check:
        if not arguments.table.exists() or arguments.table.read_text() != text:
            print(f"recorded rejections: {arguments.table} differs from the build", file=sys.stderr)
            return 1
        print(f"recorded rejections: {arguments.table} matches the build")
        return 0
    arguments.table.write_text(text)
    print(json.dumps({"file": arguments.table.as_posix(), "calls": len(calls)}))
    return 0
