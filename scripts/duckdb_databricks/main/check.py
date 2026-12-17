"""Replay DuckDB examples against Databricks without importing BigQuery exceptions."""

from __future__ import annotations

import json
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Any

from scripts.duckdb_databricks.constants import SYNTAX_CASE


def check_controls() -> None:
    """A syntax refusal is diagnostic only. Require the same first refusal on each run."""
    binary, syntax, replay = map(Path, sys.argv[1:])
    limits: str = Path("coverage/translation-duckdb/databricks/reviews/results.toml").read_text()
    examples: dict[str, str] = {}
    for path in (syntax / "cases").glob("*.jsonl"):
        for row in map(json.loads, path.read_text().splitlines()):
            examples[row["case_id"]] = row["sql"]
    cases: dict[str, dict[str, Any]] = {
        row["hash"]: row for row in json.loads(replay.read_text())["cases"]
    }
    for obligation, limit in tomllib.loads(limits)["limits"].items():
        if SYNTAX_CASE in limit:
            result: subprocess.CompletedProcess[str] = subprocess.run(
                [binary, "convert", "--dialect", "duckdb", "--target", "databricks", "--json"],
                input=examples[limit[SYNTAX_CASE]],
                capture_output=True,
                text=True,
                check=False,
            )
            if result.returncode != 1:
                raise SystemExit(f"{obligation}: expected a refusal, got {result.stderr}")
            refusal: dict[str, str] = json.loads(result.stdout)["refusals"][0]
            form: str = obligation.rsplit(".", 1)[0]
            reason: str = f"{form}: {refusal['code']} {refusal['construct']}: {refusal['reason']}"
        else:
            case: dict[str, Any] = cases[limit["hash"]]
            reason = f"{case['reference']}: {case['reasons'][0]}"
        if reason != limit["reason"]:
            raise SystemExit(f"{obligation}: refusal changed to {reason}")
