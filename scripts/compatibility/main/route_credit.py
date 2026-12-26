"""Tabulate each writer's route credit, open-input credit first."""

import argparse
import json
from pathlib import Path

from scripts.compatibility.constants import ALLOWED
from scripts.compatibility.types import Row


def route_credit(argv: list[str] | None = None) -> int:
    """Print a Markdown table of the route reports; exit 1 when any reports a mismatch."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=route_credit.__doc__)
    parser.add_argument("reports", type=Path, nargs="+", help="route reports, one per writer")
    args: argparse.Namespace = parser.parse_args(argv)
    lines: list[str] = [
        "| Writer | Open-input credit | Including test-input-only | Test-input-only | Mismatches |",
        "| --- | --- | --- | --- | --- |",
    ]
    failed: bool = False
    for path in args.reports:
        report: Row = json.loads(path.read_text())
        opened: Row = report["open_input"]
        only: Row = {mode: len(opened[mode]["test_input_only"]) for mode in ("default", ALLOWED)}
        cells: list[str] = [
            report["writer"]["target"],
            _pair(summary=opened["summary"], key="forms"),
            _pair(summary=report["summary"], key="forms"),
            f"{only['default']} / {only[ALLOWED]}",
            f"{_mismatches(report=report)} / {_mismatches(report=opened)}",
        ]
        lines.append("| " + " | ".join(cells) + " |")
        failed = failed or bool(report["failed"])
    lines.append("")
    lines.append(
        "Each figure is forms by default / with known differences allowed. Open-input credit holds"
        " for any input rows; the rest hold only on the fixture's rows."
        " Mismatches are the report's / its open-input run's."
    )
    print("\n".join(lines))
    return int(failed)


def _pair(*, summary: Row, key: str) -> str:
    return f"{summary['default'][key]} / {summary[ALLOWED][key]}"


def _mismatches(*, report: Row) -> int:
    return sum(len(report[mode]["mismatches"]) for mode in ("default", ALLOWED))
