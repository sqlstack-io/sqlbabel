"""Paths, statements and engine error texts of the relation-name probe."""

from __future__ import annotations

import re
from pathlib import Path

ROOT: Path = Path(__file__).resolve().parent.parent.parent
FIXTURES: Path = ROOT / "crates/sqlbabel-parse/src/naming/tests/fixtures"
CRATES: Path = ROOT / "crates"
SCHEMA: str = "relation_name_probe"
MISSING_TABLE: str = "relation_name_probe_missing"
MISSING_CATALOG: str = "relation_name_probe_absent"
CONTROL_WORD: str = "t1"
REMOTE_WORKERS: int = 8
IN_PROCESS_WORKERS: int = 1
BIGQUERY_ATTEMPTS: int = 5
SNOWFLAKE_ACCESS_VARIABLE: str = "SNOWFLAKE_TOKEN"

SNOWFLAKE_JOIN_WORDS: frozenset[str] = frozenset(
    {"ASOF", "CROSS", "FULL", "INNER", "JOIN", "LATERAL", "LEFT", "NATURAL", "RIGHT", "USING"}
)
SNOWFLAKE_SYNTAX_PHASE: str = "syntax_error"
BIGQUERY_OK: int = 200
BIGQUERY_BAD_REQUEST: int = 400
BIGQUERY_VERDICT_STATUSES: frozenset[int] = frozenset({BIGQUERY_BAD_REQUEST, 404})
BIGQUERY_PARSE_POSITION: re.Pattern[str] = re.compile(r" at \[\d+:\d+\]$")
DOUBLE_QUOTES: tuple[str, str] = ('"', '"')
BRACKETS: tuple[str, str] = ("[", "]")
BACKTICKS: tuple[str, str] = ("`", "`")
SQLITE_SYNTAX_ERROR: str = "syntax error"
CLICKHOUSE_SYNTAX_ERROR: str = "Code: 62."
SQLSERVER_SYNTAX_ERROR: str = "Incorrect syntax"
DATABRICKS_SYNTAX_ERRORS: tuple[str, ...] = ("PARSE_SYNTAX_ERROR", "INVALID_SQL_SYNTAX")
DATABRICKS_CANCELED: str = "CANCELED"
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
    "SELECT * FROM {word}.t0",
)
CLICKHOUSE_BARE: tuple[str, ...] = (
    "CREATE TABLE {word} (x Int32) ENGINE = Memory",
    "SELECT * FROM {word}",
    "INSERT INTO {word} VALUES (1)",
)
CLICKHOUSE_QUALIFIED: tuple[str, ...] = (
    f"CREATE TABLE {SCHEMA}.{{word}} (x Int32) ENGINE = Memory",
    f"SELECT * FROM {SCHEMA}.{{word}}",
    f"INSERT INTO {SCHEMA}.{{word}} VALUES (1)",
    "SELECT * FROM {word}.t0",
    "INSERT INTO {word}.t0 VALUES (1)",
)
FROM_FOLLOWERS: tuple[str, ...] = (
    "SELECT * FROM {word} a0",
    "SELECT * FROM t0 JOIN {word} ON TRUE",
    "SELECT * FROM t0 JOIN {word} a0 ON TRUE",
    "SELECT * FROM t0 JOIN {word} USING (x)",
    "SELECT x FROM {word} GROUP BY x",
    "SELECT x FROM {word} ORDER BY x",
)
SNOWFLAKE_BARE: tuple[str, ...] = (
    "SELECT * FROM {word}",
    f"ALTER TABLE {MISSING_TABLE} RENAME TO {{word}}",
    "CREATE TABLE {word} (x INT)",
    "CREATE VIEW {word} AS SELECT 1 AS x",
    "INSERT INTO {word} (x) SELECT 1",
    *FROM_FOLLOWERS,
)
SNOWFLAKE_QUALIFIED: tuple[str, ...] = (
    "SELECT * FROM PUBLIC.{word}",
    "CREATE TABLE PUBLIC.{word} (x INT)",
    "INSERT INTO PUBLIC.{word} (x) SELECT 1",
    "SELECT * FROM {word}.t0",
    f"CREATE VIEW {{word}}.{MISSING_CATALOG}.v AS SELECT 1 AS x",
)
BIGQUERY_BARE: tuple[str, ...] = (
    "SELECT * FROM {word}",
    f"ALTER TABLE {SCHEMA}.t0 RENAME TO {{word}}",
    *FROM_FOLLOWERS,
)
BIGQUERY_QUALIFIED: tuple[str, ...] = (
    f"SELECT * FROM {SCHEMA}.{{word}}",
    "SELECT * FROM {word}.t0",
)
DATABRICKS_BARE: tuple[str, ...] = (
    "SELECT * FROM {word}",
    f"ALTER TABLE {MISSING_CATALOG}.{SCHEMA}.{MISSING_TABLE} RENAME TO {{word}}",
    *FROM_FOLLOWERS,
)
DATABRICKS_QUALIFIED: tuple[str, ...] = (
    "SELECT * FROM default.{word}",
    "SELECT * FROM {word}.t0",
)
SQLSERVER_BARE: tuple[str, ...] = ("CREATE TABLE {word} (x INT)", "SELECT * FROM {word}")
SQLSERVER_QUALIFIED: tuple[str, ...] = (
    "CREATE TABLE dbo.{word} (x INT)",
    "SELECT * FROM dbo.{word}",
    "SELECT * FROM {word}.t0",
)
USAGE: str = """\
Every candidate word is tried bare and as a part of a qualified name in statements that name a
relation; a word is refused when one of them fails to parse while the same statement with the word
quoted does, not when it only names a missing relation. The fixtures go to
crates/sqlbabel-parse/src/naming/tests/fixtures/<engine>.json with the engine's version.

PostgreSQL reads POSTGRES_URL, ClickHouse CLICKHOUSE_URL (HTTP, default http://127.0.0.1:8123) and
SQL Server SQLSERVER_CONNECTION, an mssql-python connection string (uv run --with mssql-python).
Snowflake reads SNOWFLAKE_ACCOUNT, SNOWFLAKE_USER, SNOWFLAKE_TOKEN (a programmatic access token),
SNOWFLAKE_ROLE and SNOWFLAKE_WAREHOUSE; BigQuery the referee's service-account key and project;
Databricks DATABRICKS_HOST, DATABRICKS_CLIENT_ID, DATABRICKS_CLIENT_SECRET and
DATABRICKS_WAREHOUSE_ID. Snowflake runs without a current database, and its one fully qualified
statement names a schema that does not exist, so nothing it accepts can write; Databricks only reads
or renames a table in a catalog that does not exist; BigQuery dry-runs each statement. The
PostgreSQL probe drops and recreates its schema, so point it at a scratch server.
"""
