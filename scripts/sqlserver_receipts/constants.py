"""Committed SQL Server recordings and their parser snapshot."""

from pathlib import Path

FIXTURES: Path = Path("crates/sqlbabel-syntax-sqlserver/src/parse/tests/fixtures")
BASELINE: Path = Path("coverage/syntax-sqlserver/baseline.json")
ENGINE: str = "sqlserver"
METHOD: str = "parseonly"
ACCEPTED: str = "accepted"
EXPECTED: dict[str, str] = {"ok": ACCEPTED, "error": "rejected"}
