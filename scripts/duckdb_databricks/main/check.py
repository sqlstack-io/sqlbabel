"""Replay DuckDB refusal controls for a single target."""

from __future__ import annotations

import json
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Any

from scripts.duckdb_databricks.constants import ALIAS, SYNTAX_CASE


def _conversion(*, binary: Path, target: str, sql: str) -> dict[str, Any]:
    """Read a conversion or an explicit refusal, never a failed invocation."""
    result: subprocess.CompletedProcess[str] = subprocess.run(
        [binary, "convert", "--dialect", "duckdb", "--target", target, "--json"],
        input=sql,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode not in (0, 1):
        raise SystemExit(result.stderr)
    report: dict[str, Any] = json.loads(result.stdout)
    if report["converted"] != (result.returncode == 0):
        raise SystemExit(result.stderr)
    return report


def check_controls() -> None:
    """A syntax refusal is diagnostic only. Require the same first refusal on each run."""
    target: str = sys.argv[1]
    binary, syntax, replay = map(Path, sys.argv[2:])
    limits: str = Path(f"coverage/translation-duckdb/{target}/reviews/results.toml").read_text()
    examples: dict[str, str] = {}
    for path in (syntax / "cases").glob("*.jsonl"):
        for row in map(json.loads, path.read_text().splitlines()):
            examples[row["case_id"]] = row["sql"]
    cases: dict[str, dict[str, Any]] = {
        row["hash"]: row for row in json.loads(replay.read_text())["cases"]
    }
    for obligation, limit in tomllib.loads(limits)["limits"].items():
        if SYNTAX_CASE in limit:
            sql: str = examples[limit[SYNTAX_CASE]]
            report: dict[str, Any] = _conversion(binary=binary, target=target, sql=sql)
            if report["converted"]:
                raise SystemExit(f"{obligation}: expected a refusal")
            refusal: dict[str, str] = report["refusals"][0]
            form: str = obligation.rsplit(".", 1)[0]
            reason: str = f"{form}: {refusal['code']} {refusal['construct']}: {refusal['reason']}"
            if refusal["construct"] == ALIAS:
                probe: dict[str, Any] = _conversion(
                    binary=binary, target=target, sql=sql.rstrip().removesuffix(";") + " AS r"
                )
                blocker: str = (
                    "needs typed evidence" if probe["converted"] else probe["refusals"][0]["reason"]
                )
                print(f"{form} with a result alias: {blocker}")
        else:
            case: dict[str, Any] = cases[limit["hash"]]
            reason = f"{case['reference']}: {case['reasons'][0]}"
        if reason != limit["reason"]:
            raise SystemExit(f"{obligation}: refusal changed to {reason}")
