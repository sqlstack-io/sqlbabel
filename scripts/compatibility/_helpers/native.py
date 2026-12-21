"""Pair native DuckDB adverse controls with the recorder's exact scripts and replay keys."""

import json
import subprocess
import tempfile
import tomllib
from pathlib import Path

from scripts.compatibility._helpers.inputs import digest, pinned_snapshot
from scripts.compatibility.constants import BIGQUERY, PASSED
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row


def native_controls(*, target: str, policy: Path, binary: Path) -> list[Row]:
    pin: Row = tomllib.loads(Path("evidence.toml").read_text())["pins"]["duckdb"]
    root: Path = pinned_snapshot(dialect="duckdb", pin=pin) / "convert/duckdb"
    results: Path = (root if target == BIGQUERY else root / target) / "results"
    paths: list[str | Path] = ["--evidence", policy, "--cases", root / "cases"]
    with tempfile.TemporaryDirectory() as temp:
        pending: Path = Path(temp) / "pending"
        hashes: Path = Path(temp) / "hashes.json"
        subprocess.run(
            [
                binary,
                "pending",
                *paths,
                "--results",
                Path(temp) / "empty",
                "--out",
                pending,
                "--hashes",
                hashes,
            ],
            check=True,
        )
        sources: dict[str, str] = {
            r["case_reference"]: r["case_hash"] for r in json.loads(hashes.read_bytes())
        }
        report: Row = json.loads(
            subprocess.check_output(
                [binary, "verify", *paths, "--results", results, "--strict-errors", "--json"]
            )
        )
        controls: list[Row] = []
        for case in report["cases"]:
            key, ref = case["hash"], case["reference"]
            path: Path = pending / f"{key}.json"
            program: Row | None = json.loads(path.read_bytes()) if path.exists() else None
            if program and (program["case_reference"] != ref or program["case_hash"] != key):
                raise InputMismatch(f"wrong native program: {ref}")
            receipt: Path = results / f"{key}.json"
            if case["verdict"] == PASSED and not receipt.exists():
                raise InputMismatch(f"missing native receipt: {ref}")
            replay_only: bool = receipt.exists() and program is None
            controls.append(
                {
                    "pin": pin,
                    "source_hash": sources[ref],
                    "replay": case,
                    "replay_only": replay_only,
                    "pending": program,
                    "metadata_sha256": digest(receipt) if receipt.exists() else None,
                }
            )
        return controls
