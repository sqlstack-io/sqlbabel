"""Paths, statements and engine error texts of the relation-name probe."""

from __future__ import annotations

import re
from pathlib import Path

ROOT: Path = Path(__file__).resolve().parent.parent.parent
FIXTURES: Path = ROOT / "crates/sqlbabel-parse/src/naming/tests/fixtures"
CRATES: Path = ROOT / "crates"
SCHEMA: str = "relation_name_probe"
MISSING_TABLE: str = "relation_name_probe_missing"
REMOTE_WORKERS: int = 8
IN_PROCESS_WORKERS: int = 1
BIGQUERY_ATTEMPTS: int = 5

SNOWFLAKE_JOIN_WORDS: frozenset[str] = frozenset(
    {"ASOF", "CROSS", "FULL", "INNER", "JOIN", "LATERAL", "LEFT", "NATURAL", "RIGHT", "USING"}
)
SNOWFLAKE_SYNTAX_ERRORS: frozenset[int] = frozenset({989, 1003})
SQLITE_SYNTAX_ERROR: str = "syntax error"
CLICKHOUSE_SYNTAX_ERROR: str = "Code: 62."
SQLSERVER_SYNTAX_ERROR: str = "Incorrect syntax"
DATABRICKS_SYNTAX_ERROR: str = "PARSE_SYNTAX_ERROR"
DATABRICKS_CANCELED: str = "CANCELED"
BIGQUERY_PARSE_POSITION: re.Pattern[str] = re.compile(r" at \[\d+:\d+\]$")
QUOTED_WORD: re.Pattern[str] = re.compile(r'"([A-Z_]+)"')
SQLITE_KEYWORD_ROW: re.Pattern[str] = re.compile(r'\("([A-Z_]+)", "[A-Z_]+"\)')
CLICKHOUSE_CREATED: re.Pattern[str] = re.compile(r"TABLE (\S+) \(")
CLICKHOUSE_DEFAULT_URL: str = "http://127.0.0.1:8123"
CLICKHOUSE_DEFAULT_DATABASE: str = "default"

SHARED_BARE: tuple[str, ...] = (
    "CREATE TABLE {word} (x INTEGER)",
    "SELECT * FROM {word}",
    "ALTER TABLE t0 RENAME TO {word}",
)
SHARED_QUALIFIED: tuple[str, ...] = (
    f"CREATE TABLE {SCHEMA}.{{word}} (x INTEGER)",
    f"SELECT * FROM {SCHEMA}.{{word}}",
)
CLICKHOUSE_BARE: tuple[str, ...] = (
    "CREATE TABLE {word} (x Int32) ENGINE = Memory",
    "SELECT * FROM {word}",
)
CLICKHOUSE_QUALIFIED: tuple[str, ...] = (
    f"CREATE TABLE {SCHEMA}.{{word}} (x Int32) ENGINE = Memory",
    f"SELECT * FROM {SCHEMA}.{{word}}",
)
READ_ONLY_BARE: tuple[str, ...] = (
    "SELECT * FROM {word}",
    f"ALTER TABLE {MISSING_TABLE} RENAME TO {{word}}",
)
SNOWFLAKE_QUALIFIED: tuple[str, ...] = ("SELECT * FROM PUBLIC.{word}",)
BIGQUERY_BARE: tuple[str, ...] = (
    "SELECT * FROM {word}",
    f"ALTER TABLE {SCHEMA}.t0 RENAME TO {{word}}",
)
BIGQUERY_QUALIFIED: tuple[str, ...] = (f"SELECT * FROM {SCHEMA}.{{word}}",)
DATABRICKS_QUALIFIED: tuple[str, ...] = ("SELECT * FROM default.{word}",)
SQLSERVER_BARE: tuple[str, ...] = ("CREATE TABLE {word} (x INT)", "SELECT * FROM {word}")
SQLSERVER_QUALIFIED: tuple[str, ...] = (
    "CREATE TABLE dbo.{word} (x INT)",
    "SELECT * FROM dbo.{word}",
)
KEYWORD_SEPARATOR: str = " "
USAGE: str = """\
Every candidate word is tried bare and after a schema in statements that name a relation; a word is
refused when one of them fails to parse, not when it only names a missing relation. The fixtures go
to crates/sqlbabel-parse/src/naming/tests/fixtures/<engine>.json with the engine's version.

PostgreSQL reads POSTGRES_URL, ClickHouse CLICKHOUSE_URL (HTTP, default http://127.0.0.1:8123) and
SQL Server SQLSERVER_CONNECTION, an mssql-python connection string (uv run --with mssql-python).
Snowflake reads SNOWFLAKE_ACCOUNT, SNOWFLAKE_USER, SNOWFLAKE_TOKEN (a programmatic access token),
SNOWFLAKE_ROLE, SNOWFLAKE_WAREHOUSE and SNOWFLAKE_DATABASE; BigQuery the referee's service-account
key and project; Databricks DATABRICKS_HOST, DATABRICKS_CLIENT_ID, DATABRICKS_CLIENT_SECRET and
DATABRICKS_WAREHOUSE_ID. Their statements only read, or BigQuery dry-runs them.
"""
