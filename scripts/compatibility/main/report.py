"""Report the syntax and translation baselines separately."""

import argparse
import json
import subprocess
from pathlib import Path

from scripts.compatibility._helpers.report import render, report
from scripts.compatibility.constants import (
    ALLOWED,
    CANDIDATE,
    EMPTY,
    MATCHING_ERROR,
    ROWS,
    SNOWFLAKE,
)
from scripts.compatibility.types import Row


def _write_cases(*, path: Path, fixture: Row, opened: Row) -> None:
    """Expose the witnesses behind each form without exporting SQL, inputs or warehouse metadata."""
    from scripts.compatibility._helpers.inputs import step_blocks
    from scripts.compatibility._helpers.route_forms import credit, metric_steps

    blocks: dict[str, str] = step_blocks()
    with path.open("w", encoding="utf-8") as stream:
        for scope, result in (("open_input", opened), ("fixture", fixture)):
            for mode in ("default", ALLOWED):
                cases: Row = result[mode]["cases"]
                for form, details in result[mode]["forms"].items():
                    for ref in details["linked_cases"] or [None]:
                        case: Row = cases[ref] if ref else {}
                        record: Row = {
                            "writer": result["writer"]["target"],
                            "input": scope,
                            "mode": mode,
                            "form": form,
                            "credited": details["state"] == CANDIDATE,
                            "form_credit": details["credit"],
                            "form_state": details["state"],
                            "reader_state": details["reader_state"],
                            "nonempty": details["nonempty"],
                            "obligations": details["obligations"],
                            "missing_obligations": len(details["missing_obligations"]),
                            "unproven_steps": len(details.get("unproven_steps", [])),
                            "case": ref,
                            "source_hash": case.get("hash"),
                            "case_passed": case.get("reason") in (ROWS, EMPTY, MATCHING_ERROR),
                            "reason": case.get("reason", "no_linked_case"),
                            "mismatch": result[mode]["mismatches"].get(ref),
                            "case_credit": credit(
                                linked={ref}, cases=cases, blocks=blocks, form=form
                            )
                            if ref
                            else None,
                            "steps": case["metric_steps"]
                            if case.get("metric_steps") == metric_steps(form)
                            else case.get("steps", []),
                        }
                        print(json.dumps(record), file=stream)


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
    parser.add_argument(
        "--case-report", type=Path, help="Write one JSON line per route form and case"
    )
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
            if args.case_report:
                _write_cases(path=args.case_report, fixture=result, opened=opened)
            result["open_input"] = open_input_report(report=result, opened=opened)
            result["failed"] = result["failed"] or opened["failed"]
            print(json.dumps(result, sort_keys=True))
            return int(result["failed"])
        data: Row = report(args.dialect)
    except (KeyError, ValueError, OSError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
    print(json.dumps(data, sort_keys=True) if args.json else render(data))
    return 0
