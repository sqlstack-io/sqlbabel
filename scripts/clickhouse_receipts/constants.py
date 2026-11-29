"""The ClickHouse referee's fixed names: formats, capture, engine, server and phase wording."""

from __future__ import annotations

import re

ENGINE: str = "clickhouse"
ENGINE_VERSION: str = "26.1"
ENGINE_BUILD: str = "26.1.12.23"
IMAGE: str = "clickhouse/clickhouse-server:26.1.12.23"
IMAGE_DIGEST: str = "sha256:97507649d69317701a18907a9679b0bc717e66f72de63bee3f7abb6fc1d9f588"
RECEIPT_FORMAT: str = "sqlquack-syntax-receipt/2"
RUN_AUDIT_FORMAT: str = "sqlbabel-clickhouse-run-audit/1"
CAPTURE: str = "execute_autocommit_in_throwaway_database"
PARSER_CHECK: str = "whole_text"
RUN_PREFIX: str = "clickhouse-26.1.12.23-"
DATABASE_PREFIX: str = "chref_"

ENV_DOCKER: str = "CLICKHOUSE_REFEREE_DOCKER"
DEFAULT_DOCKER: str = "docker"
CONTAINER_PREFIX: str = "chref-"
HTTP_PORT: int = 8123
UNREACHABLE_DNS: str = "127.0.0.1"
CONFIG_DIRECTORY: str = "/etc/clickhouse-server/users.d"
CONFIG_NAME: str = "sqlbabel-referee.xml"
USER_FILES: str = "/var/lib/clickhouse/user_files/"
CONTAINER_ENVIRONMENT: tuple[str, ...] = (
    "CLICKHOUSE_SKIP_USER_SETUP=1",
    "CLICKHOUSE_DEFAULT_ACCESS_MANAGEMENT=1",
)
# The server's only change to the image's configuration. The container has no network, so the
# default ten HTTP tries and 500 S3 retries with back-off only wait, often past the case deadline,
# before the same refused connection; one try reaches that error at once. The default user may
# manage access and named collections.
REFEREE_CONFIG: str = """<clickhouse>
    <profiles>
        <default>
            <http_max_tries>1</http_max_tries>
            <s3_retry_attempts>1</s3_retry_attempts>
        </default>
    </profiles>
    <users>
        <default>
            <access_management>1</access_management>
            <named_collection_control>1</named_collection_control>
            <show_named_collections>1</show_named_collections>
            <show_named_collections_secrets>1</show_named_collections_secrets>
        </default>
    </users>
</clickhouse>
"""
START_SECONDS: float = 90.0
START_POLL_SECONDS: float = 0.5
CASE_SECONDS: float = 30.0
SERVICE_SECONDS: float = 60.0
KILL_SECONDS: float = 10.0
BODY_TAIL: int = 65536
READ_CHUNK: int = 65536
PROGRESS_EVERY: int = 500

ACCEPTED: str = "accepted"
SYNTAX_ERROR: str = "syntax_error"
SEMANTIC_ERROR: str = "semantic_error"
RUNTIME_ERROR: str = "runtime_error"
UNSUPPORTED_FEATURE: str = "unsupported_feature"
OUTCOME_ACCEPTED: str = "accepted"
OUTCOME_ERROR: str = "error"

PROBE_SQL: str = "SELECT formatQuery({sql:String})"
PROBE_PARAMETER: str = "param_sql"
VERSION_SQL: str = "SELECT version()"
ERROR_NAMES_SQL: str = (
    "SELECT number, errorCodeToName(number) FROM numbers(2000) "
    "WHERE errorCodeToName(number) != '' FORMAT TSV"
)
FLUSH_SQL: str = "SYSTEM FLUSH LOGS query_log"
LOG_SQL: str = (
    "SELECT type, exception_code, query_kind FROM system.query_log "
    "WHERE query_id = {id:String} AND type != 'QueryStart' FORMAT JSONEachRow"
)
KILL_SQL: str = "KILL QUERY WHERE query_id = {id:String} SYNC"
BEFORE_START: str = "ExceptionBeforeStart"
WHILE_PROCESSING: str = "ExceptionWhileProcessing"
FINISHED: str = "QueryFinish"
NO_QUERY_KIND: str = "None"
SYNTAX_ERROR_CODE: int = 62
TIMEOUT_CODE: str = "TMOUT"
UNSUPPORTED_CODES: frozenset[str] = frozenset(
    {"NOT_IMPLEMENTED", "SUPPORT_IS_DISABLED", "UNSUPPORTED_METHOD", "UNSUPPORTED_PARAMETER"}
)

BASIS_RAN: str = (
    "formatQuery parsed the text without running it, and the statement ran to completion"
)
BASIS_SYNTAX: str = (
    "formatQuery raised {name} (code {code}) parsing the text without running it, and execution "
    "raised the same code before any statement existed (query_log query_kind {kind})"
)
BASIS_UNSUPPORTED: str = (
    "formatQuery parsed the text without running it; execution then raised {name} (code {code}), "
    "a feature the server does not support or has disabled"
)
BASIS_BEFORE_START: str = (
    "formatQuery parsed the text without running it; execution then raised {name} (code {code}) "
    "before the query started (query_log {kind} {log_type})"
)
BASIS_WHILE_PROCESSING: str = (
    "formatQuery parsed the text without running it; execution then raised {name} (code {code}) "
    "while the query ran (query_log {kind} {log_type})"
)
BASIS_TIMEOUT: str = (
    "formatQuery parsed the text without running it; execution had no result within {seconds:g} s "
    "and the referee killed the query"
)
MESSAGE_TIMEOUT: str = "no result within {seconds:g} s"
UNDECIDED_LOST: str = "the server closed the connection before the case's reply arrived"
UNDECIDED_NO_LOG: str = (
    "execution raised code {code}, and query_log has no row saying whether before or while it ran"
)
UNDECIDED_PROBE_REFUSED: str = (
    "formatQuery raised {probe} (code {probe_code}), but execution {execution}"
)
UNDECIDED_NO_ANSWER: str = "formatQuery gave no answer: {message}"
UNDECIDED_NO_CODE: str = "execution failed without an exception code: {message}"
UNDECIDED_LOG_CODE: str = "execution raised code {code}, but query_log records code {logged}"
UNDECIDED_LOG_TYPE: str = "execution raised code {code}, and query_log records it as {log_type}"
BASIS_STATEMENTS: str = (
    "; the text is {count} statements, split where formatQuery reported each one's end, and "
    "statement {index} decided"
)
UNDECIDED_PROBE_PARSED: str = (
    "formatQuery parsed the text, but execution's parser raised {name} (query_log query_kind None)"
)
UNDECIDED_SETUP: str = "the case database or its setup failed: {message}"

CODE_IN_MESSAGE: re.Pattern[str] = re.compile(r"Code: (\d+)\. ")
EXCEPTION_MARK: str = "__exception__"
EXCEPTION_TAG_HEADER: str = "X-ClickHouse-Exception-Tag"
EXCEPTION_CODE_HEADER: str = "X-ClickHouse-Exception-Code"
MESSAGE_LIMIT: int = 1000
MESSAGE_ELLIPSIS: str = " …"
CASE_DATABASE: re.Pattern[str] = re.compile(r"\bchref_[0-9a-z_]+")
CASE_DATABASE_MASK: str = "<case_db>"
URL: re.Pattern[str] = re.compile(r"\b[a-z][a-z0-9+.-]*://\S+", re.IGNORECASE)
URL_MASK: str = "<url>"
ADDRESS: re.Pattern[str] = re.compile(r"(?<=\w)@(?=\w)")
ADDRESS_MASK: str = " at "
IP_ADDRESS: re.Pattern[str] = re.compile(r"(?<!version )\b(?:\d{1,3}\.){3}\d{1,3}\b")
IP_ADDRESS_MASK: str = "<address>"
HOST_MASK: str = "<host>"

SERVER_STATE: re.Pattern[str] = re.compile(
    r"^\s*SYSTEM\s+(?:STOP|INSTRUMENT|SHUTDOWN|KILL|ENABLE|DISABLE)\b", re.IGNORECASE
)
MULTI_STATEMENT: re.Pattern[str] = re.compile(
    r"^Code: 62\. DB::Exception: Syntax error \(Multi-statements are not allowed\): "
    r"failed at position (\d+) "
)
STATEMENT_END: str = ";"
INVENTORY_SQL: str = """
SELECT 'database' AS kind, name, '' AS db, '' AS tbl FROM system.databases
UNION ALL SELECT if(engine = 'Dictionary', 'dictionary', 'table'), name, database, ''
    FROM system.tables
    WHERE database NOT IN ('system', 'information_schema', 'INFORMATION_SCHEMA')
UNION ALL SELECT 'user', name, '', '' FROM system.users
UNION ALL SELECT 'role', name, '', '' FROM system.roles
UNION ALL SELECT 'settings_profile', name, '', '' FROM system.settings_profiles
UNION ALL SELECT 'quota', name, '', '' FROM system.quotas
UNION ALL SELECT 'row_policy', short_name, database, table FROM system.row_policies
UNION ALL SELECT 'function', name, '', '' FROM system.functions WHERE origin != 'System'
UNION ALL SELECT 'named_collection', name, '', '' FROM system.named_collections
UNION ALL SELECT 'workload', name, '', '' FROM system.workloads
UNION ALL SELECT 'resource', name, '', '' FROM system.resources
UNION ALL SELECT 'user_file', _path, '', '' FROM file('**', 'One')
FORMAT JSONEachRow
"""
DROPS: dict[str, str] = {
    "database": "DROP DATABASE IF EXISTS {name} SYNC",
    "table": "DROP TABLE IF EXISTS {db}.{name} SYNC",
    "dictionary": "DROP DICTIONARY IF EXISTS {db}.{name} SYNC",
    "user": "DROP USER IF EXISTS {name}",
    "role": "DROP ROLE IF EXISTS {name}",
    "settings_profile": "DROP SETTINGS PROFILE IF EXISTS {name}",
    "quota": "DROP QUOTA IF EXISTS {name}",
    "row_policy": "DROP ROW POLICY IF EXISTS {name} ON {db}.{tbl}",
    "function": "DROP FUNCTION IF EXISTS {name}",
    "named_collection": "DROP NAMED COLLECTION IF EXISTS {name}",
    "workload": "DROP WORKLOAD IF EXISTS {name}",
    "resource": "DROP RESOURCE IF EXISTS {name}",
}
DROP_ORDER: tuple[str, ...] = (
    "database",
    "row_policy",
    "dictionary",
    "table",
    "workload",
    "resource",
    "user",
    "role",
    "settings_profile",
    "quota",
    "function",
    "named_collection",
)
WILDCARD_TABLE: str = "*"
USER_FILE_KIND: str = "user_file"
CLEANUP_PASSES: int = 3

COMPARED_KEYS: tuple[str, ...] = ("phase", "engine_code", "parse_only_sqlstate", "capture_method")
COMMAND_RUN: str = "run"
COMMAND_COMPARE: str = "compare"
SHOWN_DIFFERENCES: int = 20
CLOUD_TABLE: str = "cloud"
CLOUD_FORM: str = "form"
CASE_KEY_SEPARATOR: str = "."
FAMILY_PART: int = 1
