"""Compare each SQL Server PARSEONLY text with its recorded and local parser verdicts."""

import argparse
import hashlib
import json
import subprocess
from collections import Counter
from pathlib import Path

from scripts.sqlserver_receipts.constants import (
    ACCEPTED,
    BASELINE,
    ENGINE,
    EXPECTED,
    FIXTURES,
    METHOD,
)
from scripts.sqlserver_receipts.exceptions import ReceiptMismatch


def _receipts(files: list[Path]) -> dict[str, str]:
    """Count a repeated statement once only if its outcome and setup agree."""
    cases: dict[str, tuple[str, list[str]]] = {}
    for path in files:
        for line in path.read_text().splitlines():
            row: dict = json.loads(line)
            sql: str = row["statement"]
            receipt: tuple[str, list[str]] = (row["outcome"], row["setup"])
            if (
                row["engine"] != ENGINE
                or row["capture_method"] != METHOD
                or row["outcome"] not in EXPECTED
                or hashlib.sha256(sql.encode()).hexdigest() != row["statement_sha256"]
                or cases.setdefault(sql, receipt) != receipt
            ):
                raise ReceiptMismatch(f"Invalid or conflicting receipt in {path}: {sql}")
    if not cases:
        raise ReceiptMismatch("No SQL Server receipts")
    return {sql: EXPECTED[outcome] for sql, (outcome, _) in cases.items()}


def _verdicts(*, binary: Path, cases: dict[str, str]) -> dict[str, str]:
    """Keep gaps separate from both accepted trees and correct refusals."""
    texts: list[str] = sorted(cases)
    run: subprocess.CompletedProcess[str] = subprocess.run(
        [binary, "parse-worker", "--parser", ENGINE],
        input="".join(json.dumps(sql) + "\n" for sql in texts),
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
    )
    verdicts: dict[str, str] = {}
    for sql, line in zip(texts, run.stdout.splitlines(), strict=True):
        result: dict = json.loads(line)
        expected: str = cases[sql]
        if result["verdict"] == ACCEPTED and result["opaque"]:
            verdict: str = f"gap:{expected}"
        elif result["verdict"] == expected:
            verdict = expected
        else:
            raise ReceiptMismatch(f"Expected {expected}, got {result}: {sql}")
        verdicts[hashlib.sha256(sql.encode()).hexdigest()] = verdict
    return verdicts


def check_receipts(argv: list[str] | None = None) -> int:
    """Check the SQL Server statement snapshot or write it for review."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--write", action="store_true")
    args: argparse.Namespace = parser.parse_args(argv)
    files: list[Path] = sorted(FIXTURES.glob("*_receipts.jsonl"))
    cases: dict[str, str] = _receipts(files)
    texts: list[str] = sorted(cases)
    verdicts: dict[str, str] = _verdicts(binary=args.binary, cases=cases)
    totals: Counter[str] = Counter(verdicts.values())
    snapshot: dict[str, object] = {
        "input_sha256": hashlib.sha256("".join(sql + "\n" for sql in texts).encode()).hexdigest(),
        "receipt_files": {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in files},
        "statements": verdicts,
    }
    print(
        f"SQL Server PARSEONLY: {totals['accepted']} trees, {totals['rejected']} refusals, "
        f"{totals['gap:accepted']} accepted and {totals['gap:rejected']} rejected gaps "
        f"on {len(texts)} distinct recorded texts"
    )
    if args.write:
        BASELINE.write_text(json.dumps(snapshot, indent=2, sort_keys=True) + "\n")
    elif snapshot != json.loads(BASELINE.read_text()):
        print(f"SQL Server receipts or verdicts changed; review {BASELINE}")
        return 1
    return 0
