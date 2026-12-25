"""Probes of the engines that run in-process or on a local server."""

from __future__ import annotations

import importlib
import os
import sqlite3
import urllib.error
import urllib.parse
import urllib.request
from typing import Any, LiteralString, cast

from scripts.relation_name_probe._helpers.words import common_words, duckdb_catalog, quoted_words
from scripts.relation_name_probe.constants import (
    BACKTICKS,
    BRACKETS,
    CLICKHOUSE_BARE,
    CLICKHOUSE_CREATED,
    CLICKHOUSE_DEFAULT_DATABASE,
    CLICKHOUSE_DEFAULT_URL,
    CLICKHOUSE_QUALIFIED,
    CLICKHOUSE_SYNTAX_ERROR,
    SCHEMA,
    SHARED_BARE,
    SHARED_QUALIFIED,
    SQLITE_SYNTAX_ERROR,
    SQLSERVER_BARE,
    SQLSERVER_QUALIFIED,
    SQLSERVER_SYNTAX_ERROR,
)
from scripts.relation_name_probe.models import Probe


def probe_duckdb() -> Probe:
    """DuckDB in-process, every keyword `duckdb_keywords()` lists."""
    import duckdb

    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    connection.execute(f"CREATE SCHEMA {SCHEMA}; CREATE TABLE t0 (x INTEGER)")

    def fails_to_parse(sql: str) -> bool:
        connection.execute("BEGIN")
        try:
            connection.execute(sql)
        except duckdb.ParserException:
            return True
        except duckdb.Error:
            return False
        finally:
            connection.execute("ROLLBACK")
        return False

    return Probe(
        engine="duckdb",
        version=duckdb.__version__,
        words=frozenset(duckdb_catalog()),
        fails_to_parse=fails_to_parse,
        bare=SHARED_BARE,
        qualified=SHARED_QUALIFIED,
    )


def probe_sqlite() -> Probe:
    """SQLite in-process, a fresh database per statement since a rename can corrupt a rollback."""

    def fails_to_parse(sql: str) -> bool:
        connection: sqlite3.Connection = sqlite3.connect(":memory:")
        connection.execute(f"ATTACH ':memory:' AS {SCHEMA}")
        connection.execute("CREATE TABLE t0 (x INTEGER)")
        try:
            connection.execute(sql)
        except sqlite3.OperationalError as error:
            return SQLITE_SYNTAX_ERROR in str(error)
        except sqlite3.Error:
            return False
        finally:
            connection.close()
        return False

    return Probe(
        engine="sqlite",
        version=sqlite3.sqlite_version,
        words=frozenset(common_words()),
        fails_to_parse=fails_to_parse,
        bare=SHARED_BARE,
        qualified=SHARED_QUALIFIED,
    )


def probe_postgres() -> Probe:
    """PostgreSQL at `POSTGRES_URL`, every keyword `pg_get_keywords()` lists."""
    import psycopg

    connection: psycopg.Connection[tuple[Any, ...]] = psycopg.connect(
        os.environ["POSTGRES_URL"], autocommit=True
    )
    for statement in (
        f"DROP SCHEMA IF EXISTS {SCHEMA} CASCADE",
        f"CREATE SCHEMA {SCHEMA}",
        f"CREATE TABLE {SCHEMA}.t0 (x INTEGER)",
        f"SET search_path = {SCHEMA}",
    ):
        connection.execute(cast(LiteralString, statement))

    def fails_to_parse(sql: str) -> bool:
        try:
            with connection.transaction():
                connection.execute(cast(LiteralString, sql))
                raise psycopg.Rollback()
        except psycopg.errors.SyntaxError:
            return True
        except psycopg.Error:
            return False
        return False

    rows: list[tuple[Any, ...]] = connection.execute(
        "SELECT word FROM pg_get_keywords()"
    ).fetchall()
    version_row: tuple[Any, ...] | None = connection.execute("SHOW server_version").fetchone()
    return Probe(
        engine="postgres",
        version=str(version_row[0] if version_row else "").split()[0],
        words=frozenset(str(row[0]).upper() for row in rows),
        fails_to_parse=fails_to_parse,
        bare=SHARED_BARE,
        qualified=SHARED_QUALIFIED,
    )


def clickhouse_run(*, sql: str, database: str = SCHEMA) -> str:
    """Run `sql` over ClickHouse's HTTP interface at `CLICKHOUSE_URL` and return its output."""
    url: str = os.environ.get("CLICKHOUSE_URL", CLICKHOUSE_DEFAULT_URL)
    query: str = urllib.parse.urlencode({"database": database})
    request: urllib.request.Request = urllib.request.Request(f"{url}/?{query}", data=sql.encode())
    return urllib.request.urlopen(request).read().decode()


def probe_clickhouse() -> Probe:
    """ClickHouse at `CLICKHOUSE_URL`, every word of the keywords `system.keywords` lists."""

    def fails_to_parse(sql: str) -> bool:
        try:
            clickhouse_run(sql=sql)
        except urllib.error.HTTPError as error:
            return CLICKHOUSE_SYNTAX_ERROR in error.read().decode()
        finally:
            for word in CLICKHOUSE_CREATED.findall(sql):
                name: str = word.split(".")[-1].strip("`")
                clickhouse_run(sql=f"DROP TABLE IF EXISTS `{name}`")
        return False

    clickhouse_run(
        sql=f"CREATE DATABASE IF NOT EXISTS {SCHEMA}", database=CLICKHOUSE_DEFAULT_DATABASE
    )
    clickhouse_run(sql="CREATE TABLE IF NOT EXISTS t0 (x Int32) ENGINE = Memory")
    catalog: str = clickhouse_run(sql="SELECT keyword FROM system.keywords")
    return Probe(
        engine="clickhouse",
        version=clickhouse_run(sql="SELECT version()").strip(),
        words=frozenset(catalog.split()),
        fails_to_parse=fails_to_parse,
        bare=CLICKHOUSE_BARE,
        qualified=CLICKHOUSE_QUALIFIED,
        quotes=BACKTICKS,
    )


def probe_sqlserver() -> Probe:
    """SQL Server at `SQLSERVER_CONNECTION`, each statement rolled back."""
    mssql_python: Any = importlib.import_module("mssql_python")
    connection: Any = mssql_python.connect(os.environ["SQLSERVER_CONNECTION"])
    connection.autocommit = False

    def fails_to_parse(sql: str) -> bool:
        try:
            connection.cursor().execute(sql)
        except mssql_python.Error as error:
            return SQLSERVER_SYNTAX_ERROR in str(error)
        finally:
            connection.rollback()
        return False

    cursor: Any = connection.cursor()
    cursor.execute("SELECT SERVERPROPERTY('ProductVersion')")
    keywords: set[str] = quoted_words(path="sqlbabel-syntax-sqlserver/src/keywords/constants.rs")
    return Probe(
        engine="sqlserver",
        version=str(cursor.fetchone()[0]),
        words=frozenset(common_words() | keywords),
        fails_to_parse=fails_to_parse,
        bare=SQLSERVER_BARE,
        qualified=SQLSERVER_QUALIFIED,
        quotes=BRACKETS,
    )
