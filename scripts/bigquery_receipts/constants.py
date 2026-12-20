"""The BigQuery referee's fixed names: the project, capture, phases, error classes and policy."""

from __future__ import annotations

import hashlib
import re
from pathlib import Path

from scripts.bigquery_receipts.models import ErrorClass
from scripts.syntax_obligations_bigquery.constants import (
    AI_SERIES_TABLE,
    ARIMA_MODEL,
    CONTRIBUTION_MODEL,
    DATASET_TOKEN,
    ENTITY_TIME_TABLE,
    FEATURE_TABLE,
    KMEANS_MODEL,
    LOGISTIC_MODEL,
    MEASURE_GRAPH,
    PCA_MODEL,
    SAMPLE_IMAGES,
    TIME_SERIES_TABLE,
    TRAINING_COLUMNS,
    TRAINING_ROWS,
    TUNED_MODEL,
    VECTOR_TABLE,
    XREG_MODEL,
)
from scripts.syntax_obligations_bigquery.models import Fixture

ENGINE: str = "bigquery"
ENGINE_VERSION: str = "unversioned service (BigQuery API v2, GoogleSQL)"
ENGINE_IDENTITY: str = "bigquery v2 jobs.insert, location US, useLegacySql false"
ENGINE_IMAGE_SHA256: str = hashlib.sha256(ENGINE_IDENTITY.encode()).hexdigest()
RECEIPT_FORMAT: str = "sqlquack-syntax-receipt/2"
RUN_AUDIT_FORMAT: str = "sqlbabel-bigquery-run-audit/1"
CAPTURE: str = "execute_autocommit_in_throwaway_database"
PARSER_CHECK: str = "whole_text"
RUN_PREFIX: str = "bigquery-"

PROJECT_VARIABLE: str = "GCP_BQ_SANDBOX_PROJECT"
PROJECT_ID_PATTERN: str = r"^[a-z][a-z0-9-]{4,28}[a-z0-9]$"
LOCATION: str = "US"
KEY_VARIABLE: str = "GCP_BQ_SANDBOX_SA_KEY"
JSON_OPEN: str = "{"
SCOPE: str = "https://www.googleapis.com/auth/bigquery"
API_ROOT: str = "https://bigquery.googleapis.com/bigquery/v2"
HTTP_TIMEOUT_SECONDS: float = 60.0
WORKERS: int = 8

MAXIMUM_BYTES_BILLED: str = "10485760"
JOB_TIMEOUT_MS: str = "60000"
POLL_SECONDS: float = 1.0
POLL_LIMIT_SECONDS: float = 120.0
MODEL_BYTES_BILLED: str = "104857600"
MODEL_JOB_TIMEOUT_MS: str = "600000"
MODEL_POLL_LIMIT_SECONDS: float = 600.0
MODEL_FIXTURE: str = "CREATE MODEL "
TABLE_EXPIRATION_MS: str = "3600000"

RUN_DATASET_PREFIX: str = "sqlquack_run_"
SECOND_DATASET_SUFFIX: str = "_2"
RUN_DATASET_PATTERN: str = r"^sqlquack_run_[a-z0-9_]+$"
NEVER_TOUCHED_PREFIXES: tuple[str, ...] = ("sqlload_",)
RUN_LABEL: str = "sqlquack_run"
JOB_PREFIX: str = "sqlbabel_"

TOKEN_PROJECT: str = "SQLQUACK_PROJECT"
TOKEN_DATASET: str = "SQLQUACK_DATASET"
TOKEN_DATASET2: str = "SQLQUACK_DATASET2"
TOKEN_DASHED_PROJECT: str = "sqlquack-project"
TOKEN_PATTERN: str = (
    r"(?<![A-Za-z0-9_])SQLQUACK_(?:PROJECT|DATASET2|DATASET)(?![A-Za-z0-9_])"
    r"|(?<![A-Za-z0-9_-])sqlquack-project(?![A-Za-z0-9_-])"
)
URL_PATTERN: str = r"[A-Za-z][A-Za-z0-9+.-]*://\S+"
EMAIL_PATTERN: str = r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+"
JOB_ID_PATTERN: str = (
    r"\b(?:sql(?:babel|quack)_[0-9a-f]{32}|job_[A-Za-z0-9_-]{8,}|script_job_[A-Za-z0-9_-]+)"
)
POSITION_PATTERN: str = r"\[(\d+):(\d+)\]"
ADDRESS_PATTERN: str = r"[A-Za-z0-9_]@[A-Za-z0-9_]"
URL_MARK: str = "<url>"
PROJECT_NUMBER_PATTERN: str = r"(?<![A-Za-z0-9_.-])\d{6,}(?=:)"
SNAPSHOT_PATTERN: str = r"@\d{10,}\b"
SNAPSHOT_MARK: str = "@<snapshot>"
READ_BEFORE_PATTERN: str = r"(Cannot read before )\d{10,}\b"
READ_BEFORE_MARK: str = r"\g<1><time>"
EMAIL_MARK: str = "<email>"
JOB_MARK: str = "<job>"

ACCEPTED: str = "accepted"
SYNTAX_ERROR: str = "syntax_error"
SEMANTIC_ERROR: str = "semantic_error"
RUNTIME_ERROR: str = "runtime_error"
OUTCOME_ACCEPTED: str = "accepted"
OUTCOME_ERROR: str = "error"
BASIS_DRY: str = "dry run raised {reason} ({code})"
BASIS_DRY_ANY: str = "dry run raised {reason} ({code}) after {first}"
BASIS_DRY_CLEAN: str = "dry run accepted the text; a query the dry run settles, not executed"
BASIS_EXECUTE: str = "execution raised {reason} ({code})"
BASIS_ROLLED_BACK: str = "execution inside a rolled-back transaction raised {reason} ({code})"
BASIS_RAN: str = "dry run accepted the text and it ran without error"
BASIS_RAN_ROLLED_BACK: str = "dry run accepted the text and it ran in a rolled-back transaction"

BASIS_DRY_HELD: str = "dry run accepted the text; held from execution: {reason}"
EVIDENCE_DRY_RUN: str = "dry_run"
EVIDENCE_DRY_RUN_HELD: str = "dry_run_held"
EVIDENCE_EXECUTED: str = "executed"

MODE_DRY_ONLY: str = "dry_run_only"
MODE_EXECUTE: str = "execute"
MODE_ROLLED_BACK: str = "execute_rolled_back"
MODE_HELD: str = "held"
MODE_CASE_DATASETS: str = "execute_in_case_datasets"
MODE_TIMED: str = "execute_until_stopped"
BASIS_CASE_DATASETS: str = "execution in the case's own datasets raised {reason} ({code})"
BASIS_RAN_CASE_DATASETS: str = "dry run accepted the text and it ran in the case's own datasets"
BASIS_TIMED: str = "execution ran until it was stopped: {reason} ({code})"
TIMED_PATTERN: str = r"\bLOOP\b|\bWHILE\s+TRUE\b"
TIMED_TIMEOUT_MS: str = "10000"
TIMED_CANCEL_SECONDS: float = 30.0
CASE_DATASET_FAMILIES: frozenset[str] = frozenset({"ddl", "dml"})
CASE_DATASET_PATTERN: str = r"\bROW\s+ACCESS\s+POLIC(?:Y|IES)\b"
CASE_DATASET_GUARD: str = (
    r"\bregion-|\bSCHEMA\s+(?:IF\s+(?:NOT\s+)?EXISTS\s+)?+"
    r"(?!(?:`SQLQUACK_PROJECT`\s*\.\s*)?SQLQUACK_DATASET2?(?![A-Za-z0-9_]))"
)
_OWN_DATASET: str = (
    r"(?!(?:`SQLQUACK_PROJECT`\s*\.\s*|`SQLQUACK_PROJECT\.)?`?SQLQUACK_DATASET2?(?![A-Za-z0-9_]))"
)
_NAME_PART: str = r"(?:`[^`]*`|[A-Za-z_][A-Za-z0-9_-]*)"
CASE_DATASET_TARGET: str = (
    r"\b(?:TABLE|VIEW|SCHEMA|FUNCTION|PROCEDURE|GRAPH|MODEL|INTO|UPDATE|FROM|MERGE|TO|CLONE|COPY|"
    r"LIKE|OF|INSERT|DELETE)\s+(?:IF\s+(?:NOT\s+)?EXISTS\s+)?+"
    + _OWN_DATASET
    + r"(?:`[^`]*\.[^`]*`|"
    + _NAME_PART
    + r"\s*\.)"
    + r"|\bON\s+"
    + _OWN_DATASET
    + r"(?:`[^`]*\.[^`]*`|"
    + _NAME_PART
    + r"(?:\s*\.\s*"
    + _NAME_PART
    + r")+)"
    + r"\s*(?:\(|\bFILTER\b|\bOPTIONS\b|;|$)"
)
CASE_DATASET_HELD: str = (
    "the statement names a dataset or regional resource outside the case's own datasets"
)
EXPORT_PATTERN: str = r"\bEXPORT\s+DATA\b"
EXPORT_URI: str = r"[A-Za-z][A-Za-z0-9+.-]*://[^'\"\s]*"
EXPORT_BUCKET: str = "gs://b/"
EXPORT_HELD: str = "EXPORT DATA writes to a bucket other than the sandbox's placeholder gs://b/"
CASE_SUFFIX: str = "_c{index:03d}"
SPEND_STOP_BYTES: int = 1073741824
CASE_BYTES_KEY: str = "case_bytes_billed"
ROLLED_BACK_PREFIX: str = "BEGIN TRANSACTION;\n"
ROLLED_BACK_SUFFIX: str = ";\nROLLBACK TRANSACTION;"

EXECUTION_FAMILIES: frozenset[str] = frozenset(
    {"utility", "transaction_session", "dml", "ddl", "security_admin"}
)
EXECUTED_FAMILIES: frozenset[str] = frozenset({"utility", "transaction_session"})
ROLLED_BACK_PATTERN: str = r"^\s*(?:INSERT|UPDATE|DELETE|MERGE)\b"
HELD: tuple[tuple[str, str], ...] = (
    (r"\bLOAD\s+DATA\b", "LOAD DATA reads files from a Cloud Storage bucket"),
    (r"\bEXPORT\s+MODEL\b", "EXPORT MODEL writes a trained model to a Cloud Storage bucket"),
    (
        r"\bCREATE\b[\s\S]*\bMODEL\b",
        "CREATE MODEL trains a model (paid BigQuery ML training), or needs a remote endpoint, a "
        "connection or model files in a bucket",
    ),
    (r"\bREMOTE\b", "a remote function or model needs a connection and an endpoint"),
    (r"\bCONNECTION\b", "the statement needs a connection resource"),
    (r"(?<!DROP )\bEXTERNAL\b", "an external table or schema needs a bucket or a connection"),
    (r"\bBQ\s*\.\s*JOBS\b", "BQ.JOBS procedures act on the project's jobs, outside the run"),
    (r"\bBQ\s*\.\s*ABORT_SESSION\b", "BQ.ABORT_SESSION acts on sessions outside the run"),
    (
        r"\b(?:RESERVATION|CAPACITY|ASSIGNMENT|BI_CAPACITY)\b",
        "reservations, capacity commitments and BI Engine are billed features",
    ),
)
ROLLED_BACK_FAMILY: str = "dml"
FAMILY_HELD: dict[str, str] = {
    "security_admin": (
        "the statement acts on the project, IAM, reservations or data policies, outside the "
        "run datasets"
    ),
}
EXECUTION_GUARD: str = (
    r"\b(?:CREATE|ALTER|DROP|UNDROP|TRUNCATE|GRANT|REVOKE|EXPORT|LOAD|INFORMATION_SCHEMA|"
    r"EXTERNAL_QUERY)\b|region-"
)
OUTSIDE_HELD: str = "the dry run reports a table or routine outside the run datasets"
GUARD_HELD: str = "the text names a statement or object the execution guard refuses"
INTERNAL_HELD: str = "every retry of the dry run gave HTTP 500 internalError"
INTERNAL_REASON: str = "internalError"
INTERNAL_STATUS: int = 500
INTERNAL_LIMIT: int = 5
ROLLED_BACK_GUARD: str = (
    r"\b(?:CREATE|ALTER|DROP|UNDROP|TRUNCATE|GRANT|REVOKE|EXPORT|LOAD|INFORMATION_SCHEMA|"
    r"EXTERNAL_QUERY|COMMIT|ROLLBACK|BEGIN)\b|region-"
)

FIXTURE_STATEMENT: str = (
    r"^CREATE (?:TABLE|FUNCTION|PROCEDURE|PROPERTY GRAPH|MODEL) "
    r"(?:SQLQUACK_DATASET\.([a-z][a-z0-9_]*)|`SQLQUACK_DATASET\.([a-z][a-z0-9_]* Q)`) "
)
OBJECT_TABLE_URI: str = r"'gs://[a-z0-9][a-z0-9._-]*/[^'\s]+'"
OBJECT_TABLE_FIXTURE: str = (
    r"^CREATE EXTERNAL TABLE SQLQUACK_DATASET\.([a-z][a-z0-9_]*) "
    r"WITH CONNECTION `([a-z][a-z0-9-]*\.[a-z][a-z0-9_]*)` "
    r"OPTIONS \( object_metadata = 'SIMPLE' , uris = \[ "
    + OBJECT_TABLE_URI
    + r"(?: , "
    + OBJECT_TABLE_URI
    + r")* \] \)$"
)

STOP_REASONS: frozenset[str] = frozenset(
    {
        "accessDenied",
        "backendError",
        "billingNotEnabled",
        "billingTierLimitExceeded",
        "bytesBilledLimitExceeded",
        "internalError",
        "quotaExceeded",
        "rateLimitExceeded",
        "resourcesExceeded",
        "responseTooLarge",
        "unauthorized",
    }
)
RETRIED_REASONS: frozenset[str] = frozenset({"backendError", "internalError", "rateLimitExceeded"})
RETRIED_STATUSES: frozenset[int] = frozenset({0, 429, 500, 502, 503, 504})
STOP_STATUSES: frozenset[int] = frozenset({401, 403})
ATTEMPTS: int = 6
BACKOFF_SECONDS: float = 1.0
BACKOFF_LIMIT_SECONDS: float = 32.0
DUPLICATE_STATUS: int = 409
NOT_FOUND_STATUS: int = 404
HTTP_ERROR_STATUS: int = 400
DONE_STATE: str = "DONE"

SYNTAX_CODE: str = "SYNTX"
PARSER_REASON: str = "invalidQuery"
PARSER_REFUSALS_FILE: Path = Path(__file__).parent / "parser_refusals.json"
PARSER_REFUSALS_FORMAT: str = "sqlbabel-bigquery-parser-refusals/1"
PARSER_GRAMMAR_SHA256: str = "38a88ee136bd770fca435b5ba4c60a45251a91daa51710fc5d783f957971737e"
PARSER_GRAMMAR: str = (
    "https://github.com/google/googlesql.git@2026.11.1 "
    "(d48c569aebd63870ff6acecf08b6611015ef1d9d) googlesql/parser/googlesql.tm"
)
PARSER_REFUSALS_READ: str = (
    "every MakeSyntaxError call's message: its string literals in order, dynamic parts as .+?, "
    "anchored at the start; the bare 'Syntax error: ' prefixes and runtime status messages are "
    "left to the generic Syntax error: class"
)
REFUSAL_CALL: str = r"MakeSyntaxError\s*\("
REFUSAL_CODE: str = "PR{number:03d}"
LITERAL_PATTERN: str = r'R"\((.*?)\)"|"((?:[^"\\]|\\.)*)"'
STRING_BUILDER: str = "absl::Str"
STRING_BUILDER_LITERAL: str = r'\s*(R"\(|")'
DYNAMIC_PART: str = ".+?"
FORMAT_SLOT: str = "%s"
BARE_SYNTAX_PATTERNS: frozenset[str] = frozenset({"^Syntax error: ", "^Syntax error: '"})
QUOTE: str = '"'
BACKSLASH: str = "\\"
COMMA: str = ","
DEPTH_CHANGE: dict[str, int] = {"(": 1, "[": 1, "{": 1, ")": -1, "]": -1, "}": -1}
PARSER_INTERNAL_CLASSES: tuple[ErrorClass, ...] = (
    ErrorClass(
        PARSER_REASON, r'^EXCEPT must be followed by ALL, DISTINCT, or "\("', "PI001", SYNTAX_ERROR
    ),
    ErrorClass(
        PARSER_REASON,
        r"^Reserved keyword '.+?' may not be used as a label name without backticks",
        "PI002",
        SYNTAX_ERROR,
    ),
)
GENERIC_SYNTAX: ErrorClass = ErrorClass(PARSER_REASON, r"^Syntax error:", SYNTAX_CODE, SYNTAX_ERROR)
SHAPE_PATTERNS: tuple[str, ...] = (
    r"^Expected keyword ",
    r"cannot have both OR REPLACE and IF NOT EXISTS",
    r"is only allowed inside of a loop body",
    r"^INNER JOIN must have an immediately following ON or USING",
    r"in set operations cannot be used without CORRESPONDING",
    r"^CREATE INDEX is not supported",
    r"^Non-path index key expression for CREATE INDEX is not supported",
    r"^Enforcement of (?:primary|foreign) keys is not supported",
    r"^Arrays of arrays are not supported",
    r"^Positional parameters are not supported",
    r"^Parameterized types are not allowed in CAST expressions",
    r"^Statement not supported: ",
    r"^Transaction control statements are supported only in scripts",
    r"^CREATE TEMPORARY (?:TABLE )?FUNCTION statements ",
    r"^Ordinals are not allowed in ",
    r"^GROUP BY ordinal not allowed in pipe AGGREGATE",
    r"^ORDER BY ordinal is not allowed in GQL",
    r"^WHERE clause is not supported inside Window function call",
    r"^HAVING modifier is not supported on analytic functions",
    r"^ORDER BY in arguments is not supported on analytic functions",
    r"^Temporary tables may not be qualified",
    r"^Temporary function name contains a period",
    r"columns must be named, but column \d+ has no name",
    r"^Column must have a type",
    r"^Parameters in function declarations must include both name and type",
    r"^No column definitions in CREATE TABLE",
    r"^ALTER (?:RESERVATION|CAPACITY|BI_CAPACITY) statements require a path expression",
    r"^Table-valued function SQL body without a RETURNS TABLE clause",
    r"^CREATE TABLE COPY cannot be used together with ",
    r"^ALTER TABLE with schema changes does not support IF EXISTS",
    r"without FROM clause cannot ",
    r"^Analytic function not allowed in SELECT without FROM clause",
    r"^Pipe AGGREGATE cannot have both an empty aggregate list",
    r"^Argument \* can only be used in COUNT\(\*\)",
    r"^LIMIT expects an integer literal or parameter",
    r"^Missing policy id",
    r"^object_type is required, but missing",
    r"options cannot be empty",
    r"SET OPTIONS cannot be empty",
    r"^There must be at least one option specified in WITH COLUMN OPTIONS",
    r"^Unsupported empty struct type",
    r"^Primary key constraints must at least have one column",
    r"^Cannot re-raise an existing exception outside of an exception handler",
)
SHAPE_CLASSES: tuple[ErrorClass, ...] = (
    ErrorClass("invalidQuery", "|".join(SHAPE_PATTERNS), "SHAPE", SEMANTIC_ERROR),
    ErrorClass("invalid", "|".join(SHAPE_PATTERNS), "SHAPE", SEMANTIC_ERROR),
)
NOT_SYNTAX_LIKE: str = r"^(?!(?:[Uu]nexpected|[Ee]xpected)\b)(?!.*\b[Ss]yntax\b)"
QUALIFIED_CLASSES: tuple[ErrorClass, ...] = tuple(
    ErrorClass(
        reason,
        r"^(?:Table|Routine|Model|PropertyGraph) \S+ must be qualified with a dataset",
        "QUALD",
        SEMANTIC_ERROR,
    )
    for reason in ("invalid", "invalidQuery")
)
DRY_RUN_CLASSES: tuple[ErrorClass, ...] = (
    *SHAPE_CLASSES,
    *QUALIFIED_CLASSES,
    ErrorClass("invalidQuery", r"^Unrecognized name:", "UNREC", SEMANTIC_ERROR),
    ErrorClass("invalidQuery", r"^Function not found:", "FUNNF", SEMANTIC_ERROR),
    ErrorClass("invalidQuery", r"^Table-valued function not found:", "TVFNF", SEMANTIC_ERROR),
    ErrorClass("invalidQuery", r"^Type not found:", "TYPNF", SEMANTIC_ERROR),
    ErrorClass("invalidQuery", r"^No matching signature for", "NOSIG", SEMANTIC_ERROR),
    ErrorClass("invalidQuery", r"^Could not cast literal", "CASTL", SEMANTIC_ERROR),
    ErrorClass("notFound", r"^Not found:", "NOTFD", SEMANTIC_ERROR),
    ErrorClass("duplicate", r"^Already Exists:", "EXIST", SEMANTIC_ERROR),
    ErrorClass(
        "invalidQuery", r"^Expected type \S+; found \S+; failed to set ", "OPTVT", SEMANTIC_ERROR
    ),
    ErrorClass("invalidQuery", r"^Unexpected TVF argument type found", "TVFAR", SEMANTIC_ERROR),
    ErrorClass("invalidQuery", NOT_SYNTAX_LIKE, "ANLYS", SEMANTIC_ERROR),
    ErrorClass("invalid", NOT_SYNTAX_LIKE, "INVLD", SEMANTIC_ERROR),
)
EXECUTE_CLASSES: tuple[ErrorClass, ...] = (
    *SHAPE_CLASSES,
    *QUALIFIED_CLASSES,
    ErrorClass("invalidQuery", r"^Unrecognized name:", "UNREC", SEMANTIC_ERROR),
    ErrorClass("invalidQuery", r"^System variable not found:", "SYSVR", SEMANTIC_ERROR),
    ErrorClass("notFound", r"^Not found:", "NOTFD", SEMANTIC_ERROR),
    ErrorClass("invalidQuery", NOT_SYNTAX_LIKE, "RUNTM", RUNTIME_ERROR),
)
CASE_DATASET_CLASSES: tuple[ErrorClass, ...] = (
    *EXECUTE_CLASSES,
    ErrorClass("duplicate", r"^Already Exists:", "EXIST", SEMANTIC_ERROR),
    ErrorClass("invalid", NOT_SYNTAX_LIKE, "INVLD", SEMANTIC_ERROR),
)
TIMED_CLASSES: tuple[ErrorClass, ...] = (
    ErrorClass(
        "stopped",
        r"^Job execution was cancelled: Job timed out after \d+ sec$",
        "TIMEO",
        RUNTIME_ERROR,
    ),
    ErrorClass(
        "stopped",
        r"^Job execution was cancelled: User requested cancellation$",
        "CANCL",
        RUNTIME_ERROR,
    ),
    *EXECUTE_CLASSES,
)

DATASET_OPTIONS: tuple[str, ...] = (
    "defaultCollation",
    "defaultRoundingMode",
    "defaultTableExpirationMs",
    "description",
    "friendlyName",
    "isCaseInsensitive",
    "labels",
    "maxTimeTravelHours",
)
MISSING: str = "missing"
BYTES_KEY: str = "bytes"
BYTE_KEYS: tuple[str, ...] = (
    "dry_run_bytes_processed",
    "dry_run_bytes_billed",
    "executed_bytes_processed",
    "executed_bytes_billed",
)
LIST_LIMIT: str = "1000"
START_STATE_KEY: str = "start_state"
END_STATE_KEY: str = "end_state"
REFEREE_COMMIT_KEY: str = "referee"
REFEREE_DIRTY: str = "+uncommitted"
REFEREE_PATHS: tuple[str, ...] = ("scripts/bigquery_receipts", "scripts/run_bigquery_receipts.py")
GIT_HEAD: tuple[str, ...] = ("git", "rev-parse", "HEAD")
GIT_STATUS: tuple[str, ...] = ("git", "status", "--porcelain", "--untracked-files=no")

COMPARED_KEYS: tuple[str, ...] = ("phase", "engine_code", "parse_only_sqlstate", "capture_method")
COMMAND_RUN: str = "run"
COMMAND_COMPARE: str = "compare"
COMMAND_PROBE: str = "probe"
COMMAND_REFUSALS: str = "refusals"
JOBS_KEY: str = "jobs"
SHOWN_DIFFERENCES: int = 20
UNMAPPED_HEAD: int = 60
FIXTURE_COLUMNS: str = "( c1 INT64 , c2 INT64 , c3 INT64 , v1 INT64 )"
KEYED_COLUMNS: str = "( c1 INT64 PRIMARY KEY NOT ENFORCED , c2 INT64 , c3 INT64 , c4 INT64 )"
FIXTURES: tuple[Fixture, ...] = (
    Fixture(name="t1", ddl=f"CREATE TABLE {DATASET_TOKEN}.t1 {FIXTURE_COLUMNS}"),
    Fixture(name="t2", ddl=f"CREATE TABLE {DATASET_TOKEN}.t2 {FIXTURE_COLUMNS}"),
    Fixture(name="pgk", ddl=f"CREATE TABLE {DATASET_TOKEN}.pgk {KEYED_COLUMNS}"),
    Fixture(
        name="pg1",
        ddl=f"CREATE TABLE {DATASET_TOKEN}.pg1 {KEYED_COLUMNS}",
    ),
    Fixture(
        name="pg2",
        ddl=f"CREATE TABLE {DATASET_TOKEN}.pg2 {KEYED_COLUMNS}",
    ),
    Fixture(
        name="pg3",
        ddl=f"CREATE TABLE {DATASET_TOKEN}.pg3 {KEYED_COLUMNS}",
    ),
    Fixture(
        name="ld1",
        ddl=(
            f"CREATE TABLE {DATASET_TOKEN}.ld1 ( string_field_0 STRING , string_field_1 STRING ) "
            "PARTITION BY _PARTITIONDATE CLUSTER BY string_field_0 OPTIONS ( friendly_name = 'a' )"
        ),
    ),
    Fixture(
        name="h1",
        ddl=(
            f"CREATE TABLE {TIME_SERIES_TABLE} ( ts TIMESTAMP , r RANGE<DATE> , c1 INT64 , "
            "v1 INT64 ) OPTIONS ( enable_change_history = TRUE )"
        ),
    ),
    Fixture(
        name="s1",
        ddl=f"CREATE TABLE {DATASET_TOKEN}.s1 ( c1 STRING , `c1 Q` STRING , c2 STRING , v1 INT64 )",
    ),
    Fixture(
        name="s1 Q",
        ddl=f"CREATE TABLE `{DATASET_TOKEN}.s1 Q` ( c1 STRING , c2 STRING , v1 INT64 )",
    ),
    Fixture(
        name="e1",
        ddl=f"CREATE TABLE {DATASET_TOKEN}.e1 AS SELECT [ 1.0 , 2.0 ] AS c1 , 1 AS c2 , 1 AS v1",
    ),
    Fixture(
        name="f1", ddl=f"CREATE FUNCTION {DATASET_TOKEN}.f1 ( x INT64 ) RETURNS INT64 AS ( x )"
    ),
    Fixture(name="p1", ddl=f"CREATE PROCEDURE {DATASET_TOKEN}.p1 ( x INT64 ) BEGIN SELECT x ; END"),
    Fixture(
        name="p3",
        ddl=f"CREATE PROCEDURE {DATASET_TOKEN}.p3 ( x INT64 , y INT64 ) BEGIN SELECT x + y ; END",
    ),
    Fixture(
        name="m2",
        ddl=(
            f"CREATE MODEL {DATASET_TOKEN}.m2 OPTIONS ( MODEL_TYPE = 'LINEAR_REG' , "
            "INPUT_LABEL_COLS = [ 'y' ] ) AS SELECT 1.0 AS x , 2.0 AS y UNION ALL "
            "SELECT 2.0 , 4.0 UNION ALL SELECT 3.0 , 6.0"
        ),
    ),
    Fixture(
        name="g2",
        ddl=(
            f"CREATE PROPERTY GRAPH {DATASET_TOKEN}.g2 NODE TABLES "
            f"( {DATASET_TOKEN}.t1 KEY ( c1 ) )"
        ),
        needs=("t1",),
    ),
    Fixture(
        name="g1",
        ddl=(
            f"CREATE PROPERTY GRAPH {DATASET_TOKEN}.g1 NODE TABLES ( {DATASET_TOKEN}.t1 KEY "
            f"( c1 ) ) EDGE TABLES ( {DATASET_TOKEN}.t2 KEY ( c1 ) SOURCE KEY ( c1 ) REFERENCES "
            "t1 ( c1 ) DESTINATION KEY ( v1 ) REFERENCES t1 ( c1 ) )"
        ),
        needs=("t1", "t2"),
    ),
    Fixture(
        name="ft1",
        ddl=(
            f"CREATE TABLE {FEATURE_TABLE} AS SELECT * FROM UNNEST ( ARRAY < STRUCT < "
            "entity_id STRING , f_1 FLOAT64 , f_2 FLOAT64 , feature_timestamp TIMESTAMP > > [ "
            "( 'id1' , 1.0 , 1.0 , TIMESTAMP '2022-06-10 12:00:00+00' ) , "
            "( 'id1' , 6.0 , NULL , TIMESTAMP '2022-06-11 10:00:00+00' ) , "
            "( 'id2' , 2.0 , 4.0 , TIMESTAMP '2022-06-10 12:00:00+00' ) ] )"
        ),
    ),
    Fixture(
        name="et1",
        ddl=(
            f"CREATE TABLE {ENTITY_TIME_TABLE} AS SELECT * FROM UNNEST ( ARRAY < STRUCT < "
            "entity_id STRING , time TIMESTAMP > > [ "
            "( 'id1' , TIMESTAMP '2022-06-11 10:00:00+00' ) , "
            "( 'id2' , TIMESTAMP '2022-06-12 10:00:00+00' ) ] )"
        ),
    ),
    Fixture(
        name="ts1",
        ddl=(
            f"CREATE TABLE {AI_SERIES_TABLE} AS SELECT TIMESTAMP_ADD ( "
            "TIMESTAMP '2024-01-01 00:00:00+00' , INTERVAL n DAY ) AS ts , k AS c1 , "
            "n + k AS v1 , CAST ( n AS FLOAT64 ) * 1.5 + k AS f1 , "
            "CAST ( MOD ( n , 5 ) AS FLOAT64 ) AS p1 , "
            "IF ( MOD ( n , 7 ) IN ( 5 , 6 ) , 1.0 , 0.0 ) AS x1 "
            "FROM UNNEST ( GENERATE_ARRAY ( 0 , 99 ) ) AS n , UNNEST ( [ 1 , 2 ] ) AS k"
        ),
    ),
    Fixture(
        name="kd1",
        ddl=(
            f"CREATE TABLE {DATASET_TOKEN}.kd1 AS SELECT * FROM UNNEST ( [ "
            "STRUCT ( 1 AS c1 , 'a' AS s1 , 10 AS v1 , TRUE AS b1 ) , "
            "( 1 , 'b' , 20 , FALSE ) , ( 2 , 'a' , 30 , TRUE ) , ( 2 , 'b' , 40 , FALSE ) ] )"
        ),
    ),
    Fixture(
        name="vs1",
        ddl=(
            f"CREATE TABLE {VECTOR_TABLE} AS SELECT * FROM UNNEST ( [ "
            "STRUCT ( 'dog' AS id , 'Best friend' AS description , [ 1.0 , 2.0 ] AS emb ) , "
            "( 'wolf' , 'The pack hunter' , [ 2.0 , 4.0 ] ) , "
            "( 'tiger' , 'The striped stalker' , [ 3.0 , -2.0 ] ) ] )"
        ),
    ),
    Fixture(
        name="se1",
        ddl=(
            f"CREATE TABLE {DATASET_TOKEN}.se1 ( description STRING , e1 STRUCT < result "
            "ARRAY < FLOAT64 > , status STRING > GENERATED ALWAYS AS ( AI.EMBED ( description , "
            "connection_id => 'us.ec1' , endpoint => 'text-embedding-005' ) ) STORED OPTIONS ( "
            "asynchronous = TRUE ) )"
        ),
    ),
    Fixture(
        name="gl1",
        ddl=(
            f"CREATE TABLE {DATASET_TOKEN}.gl1 ( id INT64 PRIMARY KEY NOT ENFORCED , "
            "name STRING , population INT64 ) AS ( SELECT 101 AS id , 'Anytown' AS name , "
            "1000 AS population )"
        ),
    ),
    Fixture(
        name="gs1",
        ddl=(
            f"CREATE TABLE {DATASET_TOKEN}.gs1 ( name STRING PRIMARY KEY NOT ENFORCED , "
            f"location_id INT64 REFERENCES {DATASET_TOKEN}.gl1 ( id ) NOT ENFORCED ) AS ( "
            "SELECT 'Store 1' AS name , 101 AS location_id UNION ALL SELECT 'Store 2' , 101 )"
        ),
        needs=("gl1",),
    ),
    Fixture(
        name=MEASURE_GRAPH,
        ddl=(
            f"CREATE PROPERTY GRAPH {DATASET_TOKEN}.{MEASURE_GRAPH} NODE TABLES ( "
            f"{DATASET_TOKEN}.gs1 AS S , {DATASET_TOKEN}.gl1 AS L PROPERTIES ( id , name , "
            "population , MEASURE ( SUM ( population ) ) AS total_population ) ) "
            f"EDGE TABLES ( {DATASET_TOKEN}.gs1 AS SL SOURCE KEY ( location_id ) "
            "REFERENCES L ( id ) DESTINATION KEY ( name ) REFERENCES S ( name ) )"
        ),
        needs=("gl1", "gs1"),
    ),
    Fixture(name="pd1", ddl=f"CREATE TABLE {DATASET_TOKEN}.pd1 ( parsed_document JSON )"),
    Fixture(
        name="tl1",
        ddl=f"CREATE TABLE {DATASET_TOKEN}.tl1 ( c1 INT64 , c2 INT64 , c3 INT64 , label INT64 )",
    ),
    Fixture(
        name="ot1",
        ddl=(
            f"CREATE EXTERNAL TABLE {DATASET_TOKEN}.ot1 WITH CONNECTION `us.c1` OPTIONS ( "
            f"object_metadata = 'SIMPLE' , uris = [ '{SAMPLE_IMAGES}' ] )"
        ),
    ),
    Fixture(
        name=LOGISTIC_MODEL,
        ddl=(
            f"CREATE MODEL {DATASET_TOKEN}.{LOGISTIC_MODEL} OPTIONS ( "
            "MODEL_TYPE = 'LOGISTIC_REG' , INPUT_LABEL_COLS = [ 'v1' ] , "
            "CALCULATE_P_VALUES = TRUE , CATEGORY_ENCODING_METHOD = 'DUMMY_ENCODING' , "
            "L1_REG = 0 , ENABLE_GLOBAL_EXPLAIN = TRUE , DATA_SPLIT_METHOD = 'CUSTOM' , "
            f"DATA_SPLIT_COL = 'is_eval' ) AS SELECT {TRAINING_COLUMNS} , "
            f"MOD ( i , 6 ) = 0 AS is_eval {TRAINING_ROWS}"
        ),
    ),
    Fixture(
        name=TUNED_MODEL,
        ddl=(
            f"CREATE MODEL {DATASET_TOKEN}.{TUNED_MODEL} OPTIONS ( MODEL_TYPE = 'LOGISTIC_REG' , "
            "INPUT_LABEL_COLS = [ 'v1' ] , NUM_TRIALS = 2 , "
            "L2_REG = HPARAM_CANDIDATES ( [ 0.1 , 1.0 ] ) , DATA_SPLIT_METHOD = 'CUSTOM' , "
            f"DATA_SPLIT_COL = 'split' ) AS SELECT {TRAINING_COLUMNS} , CASE MOD ( i , 6 ) "
            f"WHEN 0 THEN 'TEST' WHEN 3 THEN 'EVAL' ELSE 'TRAIN' END AS split {TRAINING_ROWS}"
        ),
    ),
    Fixture(
        name=KMEANS_MODEL,
        ddl=(
            f"CREATE MODEL {DATASET_TOKEN}.{KMEANS_MODEL} TRANSFORM ( c1 , c2 , "
            "ML.STANDARD_SCALER ( c3 ) OVER ( ) AS c3 , v1 ) OPTIONS ( MODEL_TYPE = 'KMEANS' , "
            f"NUM_CLUSTERS = 2 ) AS SELECT {TRAINING_COLUMNS} {TRAINING_ROWS}"
        ),
    ),
    Fixture(
        name=PCA_MODEL,
        ddl=(
            f"CREATE MODEL {DATASET_TOKEN}.{PCA_MODEL} OPTIONS ( MODEL_TYPE = 'PCA' , "
            f"NUM_PRINCIPAL_COMPONENTS = 2 ) AS SELECT {TRAINING_COLUMNS} {TRAINING_ROWS}"
        ),
    ),
    Fixture(
        name=ARIMA_MODEL,
        ddl=(
            f"CREATE MODEL {DATASET_TOKEN}.{ARIMA_MODEL} OPTIONS ( MODEL_TYPE = 'ARIMA_PLUS' , "
            "TIME_SERIES_TIMESTAMP_COL = 'ts' , TIME_SERIES_DATA_COL = 'v1' , HORIZON = 30 , "
            "HOLIDAY_REGION = 'US' , DATA_FREQUENCY = 'DAILY' , AUTO_ARIMA_MAX_ORDER = 1 ) AS "
            "SELECT ts , 100 + 5 * MOD ( n , 7 ) + DIV ( n , 10 ) AS v1 FROM UNNEST ( "
            "GENERATE_TIMESTAMP_ARRAY ( '2023-01-01' , '2024-02-04' , INTERVAL 1 DAY ) ) AS ts "
            "WITH OFFSET n"
        ),
    ),
    Fixture(
        name=XREG_MODEL,
        ddl=(
            f"CREATE MODEL {DATASET_TOKEN}.{XREG_MODEL} OPTIONS ( MODEL_TYPE = 'ARIMA_PLUS_XREG' , "
            "TIME_SERIES_TIMESTAMP_COL = 'ts' , TIME_SERIES_DATA_COL = 'v1' , HORIZON = 30 , "
            "DATA_FREQUENCY = 'DAILY' , AUTO_ARIMA_MAX_ORDER = 1 ) AS SELECT ts , "
            "MOD ( n * 3 , 10 ) AS c1 , 50 + 2 * MOD ( n * 3 , 10 ) + 3 * MOD ( n , 7 ) AS v1 "
            "FROM UNNEST ( GENERATE_TIMESTAMP_ARRAY ( '2024-01-01' , '2024-03-30' , "
            "INTERVAL 1 DAY ) ) AS ts WITH OFFSET n"
        ),
    ),
    Fixture(
        name=CONTRIBUTION_MODEL,
        ddl=(
            f"CREATE MODEL {DATASET_TOKEN}.{CONTRIBUTION_MODEL} OPTIONS ( "
            "MODEL_TYPE = 'CONTRIBUTION_ANALYSIS' , CONTRIBUTION_METRIC = 'SUM(v1)' , "
            "IS_TEST_COL = 'is_test' , DIMENSION_ID_COLS = [ 'd1' , 'd2' ] , "
            "MIN_APRIORI_SUPPORT = 0.05 ) AS SELECT IF ( MOD ( i , 2 ) = 0 , 'a' , 'b' ) AS d1 , "
            "IF ( MOD ( i , 3 ) = 0 , 'x' , 'y' ) AS d2 , 100 + i AS v1 , i > 4 AS is_test "
            "FROM UNNEST ( GENERATE_ARRAY ( 1 , 8 ) ) AS i"
        ),
    ),
)
ABSENT_OBJECTS: dict[str, str] = {
    "t3": "the table a parameterized column type's case creates, which must not exist yet",
    "f2": "the function a CREATE FUNCTION case creates, which must not exist yet",
    "p2": "the procedure a CREATE PROCEDURE case creates, which must not exist yet",
    "g9": "the property graph a CREATE PROPERTY GRAPH case creates, which must not exist yet",
    "v2": "the view a SECURE_CONTEXT case defines, which must not exist yet",
    "ld2": "the table a LOAD DATA case creates or replaces, which must not exist yet",
    "m1": "a model needs paid training, a remote connection or model files in a bucket",
    DATASET_TOKEN: "a dataset token where the object name goes, to test the path reading",
    "SELECT": "a reserved keyword where the object name goes, to test identifier quoting",
}
QUOTED_OBJECT: re.Pattern[str] = re.compile(rf"`{DATASET_TOKEN}\.([A-Za-z_][A-Za-z0-9_]* Q)`")
NAMED_OBJECT: re.Pattern[str] = re.compile(
    rf"(?<![A-Za-z0-9_]){DATASET_TOKEN}2?(?![A-Za-z0-9_])`?\s*\.\s*`?([A-Za-z_][A-Za-z0-9_]*)"
)
