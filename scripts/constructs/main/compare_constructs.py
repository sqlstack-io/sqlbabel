"""Check typed COUNT interactions against the pinned Databricks observations, offline."""

import argparse
import json
from pathlib import Path

from scripts.compatibility._helpers.compose import compose
from scripts.compatibility.constants import DATABRICKS
from scripts.compatibility.types import Row
from scripts.constructs._helpers.constructs import comparison


def compare_constructs() -> None:
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--receipts", type=Path, required=True)
    parser.add_argument("--directory", type=Path, default=Path("target"))
    parser.add_argument("--bigquery", type=Path, default=Path("target/bigquery"))
    args: argparse.Namespace = parser.parse_args()
    exact: Row = compose(directory=args.directory, root=args.receipts, target=DATABRICKS)
    report: Row = comparison(exact=exact, directory=args.directory, bigquery=args.bigquery)
    print(json.dumps(report, sort_keys=True, indent=2))
    if report["failed"]:
        raise SystemExit(1)
