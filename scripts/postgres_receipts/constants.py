"""The PostgreSQL referee's fixed names: engine, image, captures, checks and phase wording."""

from __future__ import annotations

import re

ENGINE: str = "postgres"
ENGINE_VERSION: str = "18.6"
ENGINE_BUILD: str = "18.6 (Debian 18.6-1.pgdg13+2)"
IMAGE: str = "postgres"
IMAGE_DIGEST: str = "sha256:bd5dfa494a5a259704365813dbfa5fa6b3e69be7348d43b547f540c730478583"
PINNED_IMAGE: str = f"{IMAGE}@{IMAGE_DIGEST}"
RECEIPT_FORMAT: str = "sqlquack-syntax-receipt/3"
RUN_AUDIT_FORMAT: str = "sqlbabel-postgres-run-audit/1"
RUN_PREFIX: str = "postgres-18.6-"

CAPTURE_ROLLED_BACK: str = "execute_in_rolled_back_transaction"
CAPTURE_AUTOCOMMIT: str = "execute_autocommit_in_throwaway_database"
CAPTURES: frozenset[str] = frozenset({CAPTURE_ROLLED_BACK, CAPTURE_AUTOCOMMIT})

ENV_DOCKER: str = "POSTGRES_REFEREE_DOCKER"
DEFAULT_DOCKER: str = "docker"
CONTAINER_PREFIX: str = "pgref-"
PORT: int = 5432
USER: str = "postgres"
CONTAINER_ENVIRONMENT: tuple[str, ...] = ("POSTGRES_HOST_AUTH_METHOD=trust",)
START_SECONDS: float = 90.0
START_POLL_SECONDS: float = 0.5
CONNECT_SECONDS: int = 10
CLIENT_ENCODING: str = "UTF8"
PROGRESS_EVERY: int = 500

MAINTENANCE_DATABASE: str = "postgres"
PARSE_DATABASE: str = "sqlquack_parse_only"
PARSE_DATABASE_OID: int = 16384
THROWAWAY_DATABASE: str = "sqlquack_throwaway"
VERSION_SQL: str = "SHOW server_version"
OID_SQL: str = "SELECT oid FROM pg_database WHERE datname = current_database()"
CREATE_DATABASE: str = "CREATE DATABASE {name}"
DROP_DATABASE: str = "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
RESET_SYSTEM: str = "ALTER SYSTEM RESET ALL"
BEGIN: str = "BEGIN"
ROLLBACK: str = "ROLLBACK"
INVENTORY_SQL: str = """
SELECT 'database', datname FROM pg_database
UNION ALL SELECT 'tablespace', spcname FROM pg_tablespace
UNION ALL SELECT 'role', rolname FROM pg_roles
UNION ALL SELECT 'subscription', subname FROM pg_subscription
UNION ALL SELECT 'replication_slot', slot_name FROM pg_replication_slots
UNION ALL SELECT 'prepared_transaction', gid FROM pg_prepared_xacts
UNION ALL SELECT 'role_setting', setdatabase || '/' || setrole FROM pg_db_role_setting
UNION ALL SELECT 'system_setting', name FROM pg_file_settings
    WHERE sourcefile LIKE '%/postgresql.auto.conf'
"""
DATABASE_KIND: str = "database"
SYSTEM_SETTING_KIND: str = "system_setting"
CLEANUP_PASSES: int = 3
CATALOGUE_SQL: str = """  -- each database-local catalogue's row count and newest row version
WITH catalogues AS MATERIALIZED (
  SELECT c.relname FROM pg_catalog.pg_class AS c
  WHERE c.relnamespace = 'pg_catalog'::regnamespace AND c.relkind = 'r' AND NOT c.relisshared
    AND c.relname <> 'pg_statistic'
)
SELECT relname, (xpath('/row/n/text()', query_to_xml(format(
  'SELECT count(*) || ''/'' || coalesce(max(xmin::text::bigint), 0) AS n FROM pg_catalog.%I',
  relname
), false, true, '')))[1]::text FROM catalogues ORDER BY relname
"""
BEGIN_CHECK: str = "BEGIN READ WRITE"
CHECK_BODIES: str = "SET LOCAL check_function_bodies = on"

DO_BLOCK: str = "do_block"
SQL_FUNCTION: str = "sql_function"
WHOLE_TEXT: str = "whole_text"
DOLLAR_TAG: str = "sqlquack"
DO_BLOCK_TEXT: str = "DO {tag}BEGIN IF false THEN {sql}\n; END IF; END{tag}"
SQL_FUNCTION_TEXT: str = (
    "CREATE FUNCTION pg_temp.sqlquack_parse_only(anyelement) RETURNS void LANGUAGE sql "
    "AS {tag}{sql}{tag}"
)
PLPGSQL_STATEMENT_WORDS: frozenset[str] = frozenset(
    {"BEGIN", "CLOSE", "COMMIT", "DECLARE", "END", "EXECUTE", "FETCH", "MOVE", "ROLLBACK", "TABLE"}
)
INTO_WORD: str = "INTO"
INTO_NOT_TARGET_AFTER: frozenset[str] = frozenset({"INSERT", "MERGE"})
INTO_NOT_TARGET_FIRST: str = "IMPORT"
CREATE_WORD: str = "CREATE"
ROUTINE_PREFIXES: frozenset[str] = frozenset({"OR", "REPLACE"})
ROUTINE_WORDS: frozenset[str] = frozenset({"FUNCTION", "PROCEDURE"})
BLOCK_OPENERS: frozenset[str] = frozenset({"BEGIN", "CASE"})
BLOCK_CLOSER: str = "END"
STATEMENT_END: str = ";"
OPEN_PAREN: str = "("
CLOSE_PAREN: str = ")"
STRING_TOKEN: str = "'"
QUOTED_TOKEN: str = '"'
NUMBER_TOKEN: str = "0"
WORD: re.Pattern[str] = re.compile(r"[A-Za-z_\u0080-\uffff][A-Za-z0-9_$\u0080-\uffff]*")
NUMBER: re.Pattern[str] = re.compile(r"[0-9][0-9A-Za-z_.]*|\.[0-9][0-9A-Za-z_.]*")
DOLLAR_OPEN: re.Pattern[str] = re.compile(
    r"\$(?:[A-Za-z_\u0080-\uffff][A-Za-z0-9_\u0080-\uffff]*)?\$"
)
STRING_PREFIX: re.Pattern[str] = re.compile(r"(?:[EeBbXxNn]|[Uu]&)'")
ESCAPE_PREFIXES: frozenset[str] = frozenset({"E", "e"})
WHITESPACE: str = " \t\n\r\f\v"
LINE_COMMENT: str = "--"
BLOCK_COMMENT_OPEN: str = "/*"
BLOCK_COMMENT_CLOSE: str = "*/"
QUOTE: str = "'"
DOUBLE_QUOTE: str = '"'
BACKSLASH: str = "\\"
NEWLINE: str = "\n"

ACCEPTED: str = "accepted"
SYNTAX_ERROR: str = "syntax_error"
SEMANTIC_ERROR: str = "semantic_error"
RUNTIME_ERROR: str = "runtime_error"
UNSUPPORTED_FEATURE: str = "unsupported_feature"
RAW_PARSER_REFUSAL: str = "raw_parser_refusal"
OUTCOME_ACCEPTED: str = "accepted"
OUTCOME_ERROR: str = "error"
SYNTAX_SQLSTATES: frozenset[str] = frozenset({"42601"})
SEMANTIC_CLASSES: frozenset[str] = frozenset({"42", "3F", "3D", "26", "34"})
UNSUPPORTED_SQLSTATES: frozenset[str] = frozenset({"0A000"})
CLASS_WIDTH: int = 2
BASIS_RAN: str = "ran"
BASIS_PARSE_ONLY: str = "parse-only sqlstate {sqlstate}"
BASIS_AFTER_PARSE: str = "sqlstate_after_parse {sqlstate}"
BASIS_CLASS: str = "sqlstate class {sqlclass}"
BASIS_SQLSTATE: str = "sqlstate {sqlstate}"
BASIS_RAW_PARSER: str = "parse-only sqlstate {sqlstate}, and the raw parser refused the text"
ORACLE_KEY: str = "oracle"
REFUSED_KEY: str = "refused"
UNDECIDED_LOST: str = "the server closed the connection before the case's answer arrived"
UNDECIDED_SETUP: str = "the case's setup failed: {message}"
UNDECIDED_NO_SQLSTATE: str = "the server answered with an error that carries no SQLSTATE: {message}"

COMMAND_RUN: str = "run"
COMMAND_COMPARE: str = "compare"
CASES_GLOB: str = "*.jsonl"
CASE_KEY_SEPARATOR: str = "."
FAMILY_PART: int = 1
RECEIPT_SUFFIX: str = ".jsonl"
INPUT_KEYS: tuple[tuple[str, str], ...] = (
    ("sql_sha256", "sql_sha256"),
    ("setup_sha256", "setup_sha256"),
    ("session_sha256", "session_sha256"),
    ("capture", "capture_method"),
)
COMPARED_KEYS: tuple[str, ...] = (
    "phase",
    "phase_basis",
    "outcome",
    "sqlstate",
    "engine_code",
    "parse_only_sqlstate",
    "parser_check",
    "raw_parser",
    "capture_method",
    "message",
    "capture_sha256",
    "sql_sha256",
    "setup_sha256",
    "session_sha256",
    "session_parameters",
)
RUN_BOUND_KEYS: frozenset[str] = frozenset({"capture_sha256"})
SHOWN_EXAMPLES: int = 3
UNDECIDED_REASONS_KEY: str = "undecided_reasons"
ROW_STATUSES: frozenset[str] = frozenset({"TUPLES_OK", "COMMAND_OK", "EMPTY_QUERY"})
