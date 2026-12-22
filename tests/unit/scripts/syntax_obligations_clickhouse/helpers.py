"""A small root holding one form of the committed ClickHouse catalogue, built in a subprocess."""

from __future__ import annotations

import json
import subprocess
import sys
import tomllib
from pathlib import Path

from scripts.grammar_catalogue._helpers.toml_out import write_tables
from scripts.grammar_obligations.types import Row
from scripts.syntax_obligations_clickhouse.constants import CASES_DIR, FAMILIES

REPOSITORY: Path = Path(__file__).parents[4]
ROOT: Path = REPOSITORY / "coverage" / "syntax-clickhouse"
BUILD_MODULE: str = "scripts.build_syntax_obligations_clickhouse"
EMPTY_CATALOGUE: str = "# no forms\n"


def small_root(*, directory: Path, family: str, form: str) -> Path:
    """A root containing one committed form and its own readings, limits and suppressions."""
    root: Path = directory / "root"
    (root / "catalogue").mkdir(parents=True)
    for other in FAMILIES:
        (root / "catalogue" / f"{other}.toml").write_text(EMPTY_CATALOGUE)
    committed: list[Row] = tomllib.loads((ROOT / "catalogue" / f"{family}.toml").read_text())[
        "form"
    ]
    rows: list[Row] = list(filter(lambda row: row["id"] == form, committed))
    write_tables(
        path=root / "catalogue" / f"{family}.toml", header="# one form", tables=[("form", rows)]
    )
    limits: dict[str, list[Row]] = tomllib.loads((ROOT / "limits.toml").read_text())
    write_tables(
        path=root / "limits.toml",
        header="# one form",
        tables=[
            (key, list(filter(lambda row: row["form"] == form, group)))
            for key, group in limits.items()
        ],
    )
    return root


def built_cases(*, root: Path, evidence: Path, family: str) -> list[Row]:
    """The family's cases after the build wrote them under `evidence`."""
    subprocess.run(
        [sys.executable, "-m", BUILD_MODULE, "--root", str(root), "--evidence", str(evidence)],
        cwd=REPOSITORY,
        capture_output=True,
        text=True,
        check=True,
    )
    lines: list[str] = (evidence / CASES_DIR / f"{family}.jsonl").read_text().splitlines()
    return [json.loads(line) for line in filter(str.strip, lines)]
