"""Report the syntax and translation baselines separately."""

import argparse
import json
import subprocess
from pathlib import Path

from scripts.compatibility._helpers.report import render, report
from scripts.compatibility.constants import SNOWFLAKE
from scripts.compatibility.types import Row


def run_report(argv: list[str] | None = None) -> int:
    """Read pinned source receipts and committed results without replay."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=run_report.__doc__)
    parser.add_argument("dialect", choices=["snowflake", "bigquery"])
    parser.add_argument("--json", action="store_true")
    parser.add_argument(
        "--route",
        choices=["databricks", "bigquery", "clickhouse"],
        help="Replay trusted reader exports on local DuckDB and compare frozen observations",
    )
    parser.add_argument("--directory", type=Path, default=Path("target"))
    parser.add_argument("--receipts", type=Path)
    args: argparse.Namespace = parser.parse_args(argv)
    try:
        if args.route:
            from scripts.compatibility._helpers.compose import compose, open_input_report

            if args.dialect != SNOWFLAKE or not args.receipts:
                parser.error("--route requires snowflake and --receipts")
            result: Row = compose(directory=args.directory, root=args.receipts, target=args.route)
            opened: Row = compose(
                directory=args.directory, root=args.receipts, target=args.route, open_input=True
            )
            result["open_input"] = open_input_report(report=result, opened=opened)
            result["failed"] = result["failed"] or opened["failed"]
            print(json.dumps(result, sort_keys=True))
            return int(result["failed"])
        data: Row = report(args.dialect)
    except (KeyError, ValueError, OSError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
    print(json.dumps(data, sort_keys=True) if args.json else render(data))
    return 0
