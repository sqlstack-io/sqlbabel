"""Report the syntax and translation baselines separately."""

import argparse
import json
import subprocess

from scripts.compatibility._helpers.report import render, report
from scripts.compatibility.types import Row


def run_report(argv: list[str] | None = None) -> int:
    """Read pinned source receipts and committed results without replay."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=run_report.__doc__)
    parser.add_argument("dialect", choices=["snowflake", "bigquery"])
    parser.add_argument("--json", action="store_true")
    args: argparse.Namespace = parser.parse_args(argv)
    try:
        data: Row = report(args.dialect)
    except (KeyError, ValueError, OSError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
    print(json.dumps(data, sort_keys=True) if args.json else render(data))
    return 0
