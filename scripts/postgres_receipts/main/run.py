"""Record PostgreSQL 18.6 receipts for case files, or compare two sets of receipts."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from scripts.postgres_receipts._helpers.run import (
    by_case,
    compare,
    differs,
    pinned_image,
    read_cases,
    record,
    unrecorded,
)
from scripts.postgres_receipts.constants import COMMAND_COMPARE, COMMAND_RUN
from scripts.postgres_receipts.types import Row


def _parser() -> argparse.ArgumentParser:
    """The command line: run and compare."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    commands: argparse._SubParsersAction = parser.add_subparsers(dest="command", required=True)
    run: argparse.ArgumentParser = commands.add_parser(COMMAND_RUN)
    run.add_argument("--cases", type=Path, nargs="+", required=True)
    run.add_argument("--out", type=Path, required=True)
    run.add_argument("--private", type=Path, required=True)
    run.add_argument("--only", nargs="*", default=None)
    run.add_argument("--unrecorded-in", type=Path, default=None, metavar="RECEIPTS")
    run.add_argument("--image", type=pinned_image, required=True)
    run.add_argument("--raw-parser", type=Path, required=True, metavar="ORACLE")
    pair: argparse.ArgumentParser = commands.add_parser(COMMAND_COMPARE)
    pair.add_argument("--first", type=Path, nargs="+", required=True)
    pair.add_argument("--second", type=Path, nargs="+", required=True)
    return parser


def _selected_cases(arguments: argparse.Namespace) -> list[Row]:
    """The cases of the files, narrowed to --only and to those --unrecorded-in lacks."""
    cases: list[Row] = read_cases(arguments.cases)
    if arguments.only:
        chosen: set[str] = set(arguments.only)
        cases = [case for case in cases if str(case["case_id"]) in chosen]
    if arguments.unrecorded_in is not None:
        cases = unrecorded(cases=cases, receipts=by_case([arguments.unrecorded_in]))
    return cases


def run_referee(argv: list[str] | None = None) -> int:
    """`run` the cases on the image the Makefile pins by digest, or `compare` two receipt sets."""
    arguments: argparse.Namespace = _parser().parse_args(argv)
    if arguments.command == COMMAND_COMPARE:
        report: Row = compare(first=arguments.first, second=arguments.second)
        print(json.dumps(report, indent=2, sort_keys=True, ensure_ascii=False))
        return 1 if differs(report) else 0
    summary: Row = record(
        cases=_selected_cases(arguments),
        out=arguments.out,
        private=arguments.private,
        image=arguments.image,
        raw_parser=arguments.raw_parser,
    )
    print(json.dumps(summary, sort_keys=True))
    return 0
