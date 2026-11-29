"""Record ClickHouse 26.1.12.23 receipts for case files, or compare two runs."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from scripts.clickhouse_receipts._helpers.run import (
    cloud_forms,
    compare,
    read_cases,
    record,
    split_cloud,
)
from scripts.clickhouse_receipts.constants import COMMAND_COMPARE, COMMAND_RUN, SHOWN_DIFFERENCES
from scripts.clickhouse_receipts.types import Row


def _parser() -> argparse.ArgumentParser:
    """The command line: run and compare."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    commands: argparse._SubParsersAction = parser.add_subparsers(dest="command", required=True)
    run: argparse.ArgumentParser = commands.add_parser(COMMAND_RUN)
    run.add_argument("--cases", type=Path, nargs="+", required=True)
    run.add_argument("--out", type=Path, required=True)
    run.add_argument("--private", type=Path, required=True)
    run.add_argument("--shuffle", type=int, default=None)
    run.add_argument("--only", nargs="*", default=None)
    run.add_argument("--select", type=Path, default=None)
    run.add_argument("--skip-cloud", type=Path, default=None, metavar="CLOUD_TOML")
    pair: argparse.ArgumentParser = commands.add_parser(COMMAND_COMPARE)
    pair.add_argument("first", type=Path)
    pair.add_argument("second", type=Path)
    return parser


def _selected_cases(arguments: argparse.Namespace) -> list[Row]:
    """The cases of the files, only those named by --only or --select when either is given."""
    cases: list[Row] = read_cases(arguments.cases)
    chosen: set[str] = set(arguments.only or [])
    if arguments.select is not None:
        chosen |= {
            line.strip() for line in arguments.select.read_text().splitlines() if line.strip()
        }
    if chosen:
        cases = [case for case in cases if str(case["case_id"]) in chosen]
    return cases


def run_referee(argv: list[str] | None = None) -> int:
    """`run --cases FILE... --out DIR --private DIR [--skip-cloud cloud.toml]` or `compare A B`."""
    arguments: argparse.Namespace = _parser().parse_args(argv)
    if arguments.command == COMMAND_COMPARE:
        differ: list[str] = compare(first=arguments.first, second=arguments.second)
        print("\n".join(differ[:SHOWN_DIFFERENCES]), file=sys.stderr)
        return 1 if differ else 0
    cases: list[Row] = _selected_cases(arguments)
    forms: set[str] = set() if arguments.skip_cloud is None else cloud_forms(arguments.skip_cloud)
    kept, skipped = split_cloud(cases=cases, forms=forms)
    report: Row = record(
        cases=kept,
        skipped=skipped,
        out=arguments.out,
        private=arguments.private,
        seed=arguments.shuffle,
    )
    print(json.dumps(report, sort_keys=True))
    return 0
