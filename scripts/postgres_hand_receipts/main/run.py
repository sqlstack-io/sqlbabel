"""Write a dialect's hand cases from its reviewed list, or check and scan the signed receipts."""

from __future__ import annotations

import argparse
import subprocess
from collections.abc import Callable
from pathlib import Path

from scripts.postgres_hand_receipts._helpers.entries import read_entries, signed
from scripts.postgres_hand_receipts._helpers.phases import (
    recorded_problems,
    scan_signed,
    write_cases,
)
from scripts.postgres_hand_receipts.constants import (
    CHECK_ARGUMENTS,
    CHECK_TIMEOUT_SECONDS,
    COMMAND_CASES,
    COMMAND_CHECK,
    HAND_DIALECTS,
    HAND_DIR,
    POSTGRES_HAND,
)
from scripts.postgres_hand_receipts.models import HandDialect


def _parser() -> argparse.ArgumentParser:
    """The command line: cases and check, for one dialect."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dialect", choices=sorted(HAND_DIALECTS), default=POSTGRES_HAND.name)
    commands: argparse._SubParsersAction = parser.add_subparsers(dest="command", required=True)
    cases: argparse.ArgumentParser = commands.add_parser(COMMAND_CASES)
    cases.add_argument("--out", type=Path, required=True)
    check: argparse.ArgumentParser = commands.add_parser(COMMAND_CHECK)
    check.add_argument(
        "--evidence", type=Path, required=True, help="the dialect's syntax evidence directory"
    )
    check.add_argument(
        "--binary", type=Path, required=True, help="the sqlbabel binary whose check scans them"
    )
    return parser


def _check_exit(*, binary: Path, dialect: HandDialect) -> Callable[[str], int]:
    """A function giving `sqlbabel check --dialect <dialect>`'s exit code on SQL."""

    def run(sql: str) -> int:
        done: subprocess.CompletedProcess[str] = subprocess.run(  # noqa: S603
            [str(binary), *CHECK_ARGUMENTS, dialect.name],
            input=sql,
            capture_output=True,
            text=True,
            timeout=CHECK_TIMEOUT_SECONDS,
            check=False,
        )
        return done.returncode

    return run


def run_hand_receipts(argv: list[str] | None = None) -> int:
    """`cases` writes the referee cases; `check` fails on a bad receipt or a wrong refusal."""
    arguments: argparse.Namespace = _parser().parse_args(argv)
    dialect: HandDialect = HAND_DIALECTS[arguments.dialect]
    list_text: str = dialect.list_path.read_text(encoding="utf-8")
    entries, listed = read_entries(list_text)
    if arguments.command == COMMAND_CASES:
        return write_cases(entries=entries, problems=listed, out=arguments.out, dialect=dialect)
    hand: Path = arguments.evidence / HAND_DIR
    problems: list[str] = listed + recorded_problems(entries=entries, hand=hand, dialect=dialect)
    if problems:
        print("\n".join(problems))
        return 1
    if not signed(list_text=list_text, review=dialect.review_path):
        print(f"hand receipts: {dialect.list_path} has no current sign-off, so they feed no scan")
        return 0
    check: Callable[[str], int] = _check_exit(binary=arguments.binary, dialect=dialect)
    return scan_signed(entries=entries, hand=hand, check=check, dialect=dialect)
