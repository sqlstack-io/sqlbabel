"""Recorder identity, file formats and defaults."""

from __future__ import annotations

import re

RECORDER_NAME: str = "sqlbabel-record"
RECORDER_VERSION: str = "0.1.0"
EVIDENCE_FORMAT: int = 1
MERGE: str = "MERGE"
REQUIRED_MERGE_COUNTS: frozenset[str] = frozenset(
    {"number of rows inserted", "number of rows updated"}
)
COUNTED_DML: frozenset[str] = frozenset({"INSERT", "UPDATE", "DELETE", "MERGE"})
MERGE_COUNTS: frozenset[str] = frozenset(
    {"number of rows inserted", "number of rows updated", "number of rows deleted"}
)
CREATE_TABLE: str = "CREATE TABLE"
FLOW_OPERATOR: str = "->>"
IMMEDIATE: str = "EXECUTE IMMEDIATE "
IMMEDIATE_READ: re.Pattern[str] = re.compile(
    r"EXECUTE IMMEDIATE (?:'(SELECT -?[0-9]+)'|"
    r"\$\$DECLARE stmt VARCHAR DEFAULT '(SELECT -?[0-9]+)'; res RESULTSET; "
    r"BEGIN res := \(EXECUTE IMMEDIATE :stmt\); RETURN TABLE\(res\); END;\$\$)",
    re.IGNORECASE | re.ASCII,
)
ASSIGNED_READ: re.Pattern[str] = re.compile(
    r"SET ([a-z][a-z0-9_]*) = '(SELECT -?[0-9]+)'", re.IGNORECASE | re.ASCII
)
STAGED_READ: re.Pattern[str] = re.compile(
    r"COPY INTO @([A-Za-z][A-Za-z0-9_]*)/([A-Za-z][A-Za-z0-9_]*\.sql) "
    r"FROM \(SELECT '(SELECT -?[0-9]+ AS [A-Z][A-Z0-9_]*)'\) "
    r"FILE_FORMAT = \(TYPE = CSV COMPRESSION = NONE\) SINGLE = TRUE"
)
MISSING_VARIABLE_ERROR: int = 2211
EXACT_CALL_TYPES: frozenset[str] = frozenset({"FIXED", "TEXT", "BOOLEAN"})
TABLE_COPIES: frozenset[str] = frozenset({"AS", "LIKE"})
DEFAULT_PENDING_DIR: str = "evidence/pending"
DEFAULT_RESULTS_DIR: str = "evidence/results"
REPOSITORY_MARKER: str = "sqlbabel.toml"
DEFAULT_BATCH_SIZE: int = 20
QUERY_TAG: str = "sqlbabel-record"
CONNECTION_ENVIRONMENT: str = "SQLBABEL_SNOWFLAKE_CONNECTION"
WAREHOUSE_ENVIRONMENT: str = "SQLBABEL_SNOWFLAKE_WAREHOUSE"
CONNECTION_OVERRIDES: dict[str, str] = {
    "SNOWFLAKE_ACCOUNT": "account",
    "SNOWFLAKE_USER": "user",
    "SNOWFLAKE_ROLE": "role",
    "SNOWFLAKE_AUTHENTICATOR": "authenticator",
    "SNOWFLAKE_HOST": "host",
    "SNOWFLAKE_DATABASE": "database",
    "SNOWFLAKE_SCHEMA": "schema",
}
RESULT_FORMAT_PARAMETER: str = "PYTHON_CONNECTOR_QUERY_RESULT_FORMAT"
ARROW_RESULT_FORMAT: str = "ARROW"
RECORDABLE_SQLSTATE_CLASSES: frozenset[str] = frozenset({"0A", "21", "22", "42"})
RECORDABLE_FUNCTION_ERRORS: frozenset[tuple[int, str]] = frozenset({(100357, "P0000")})
EXPECTED_FUNCTION_ERRORS: dict[tuple[int, str], str] = {
    (100254, "P0000"): (
        "unparsable or non-4326 WKB: st-geographyfromwkb t003/t004, st-geometryfromwkb t004"
    ),
    (100255, "P0000"): (
        "unparsable or non-4326 WKT: st-geographyfromwkt t003/t004, st-geometryfromwkt t004"
    ),
    (100256, "P0000"): "unrecognised geo input: to-geography t005/t006, to-geometry t005",
    (100281, "P0000"): "ST_X of a non-point: st-x t002",
    (100282, "P0000"): "ST_Y of a non-point: st-y t002",
    (100319, "P0000"): (
        "geohash precision 0: st-geohash t003, st-geogfromgeohash t004, st-geomfromgeohash t003"
    ),
    (100344, "P0000"): "ST_AZIMUTH of a non-point: st-azimuth t003",
    (100388, "P0000"): (
        "SRID mismatch: st-contains, st-coveredby, st-covers, st-disjoint, "
        "st-distance, st-intersects, st-makeline t003"
    ),
    (100401, "P0000"): "a polygon as a line: st-endpoint t002, st-startpoint t002, st-pointn t003",
    (100402, "P0000"): "point index out of bounds: st-pointn t002",
    (100404, "P0000"): "unsupported SRID: st-transform t003",
    (100410, "P0000"): (
        "H3 resolution 16: h3-coverage t004, h3-latlng-to-cell t003, "
        "h3-point-to-cell t002, h3-polygon-to-cells t002, and their string forms"
    ),
    (100411, "P0000"): "NaN latitude: h3-latlng-to-cell t004 and its string form",
    (100412, "P0000"): "H3 unspecified error for a negative k: h3-grid-disk t003",
    (100415, "P0000"): (
        "H3 target resolution out of range: h3-cell-to-children t002 and its string "
        "form, h3-cell-to-parent t003"
    ),
    (100418, "P0000"): "too many H3 cells: h3-coverage t003 and its string form",
    (100422, "P0000"): (
        "mixed H3 resolutions: h3-grid-distance t003, h3-uncompact-cells t002/t003 "
        "and its string form"
    ),
}
DATA_EXCEPTION_SQLSTATE_CLASSES: frozenset[str] = frozenset({"22"})
SESSION_DEPENDENT_SQLSTATES: frozenset[str] = frozenset({"42501"})
SESSION_FAILURE_SQLSTATE_CLASSES: frozenset[str] = frozenset({"08", "28", "53", "57", "XX"})
INTERNAL_SQLSTATE_CLASS: str = "XX"
HASH_NAME_LENGTH: int = 64
NANOSECOND_TYPE_NAMES: frozenset[str] = frozenset(
    {"TIMESTAMP_NTZ", "TIMESTAMP_LTZ", "TIMESTAMP_TZ", "TIME"}
)
MICROSECOND_SCALE: int = 6
NANOSECOND_UNIT: str = "ns"
NANOS_PER_MICRO: int = 1000
QUERY_ID_CHARACTERS: frozenset[str] = frozenset("0123456789abcdefABCDEF-")
HEX_DIGITS: frozenset[str] = frozenset("0123456789abcdef")
PENDING_KEYS: frozenset[str] = frozenset(
    {
        "format",
        "case_hash",
        "case_reference",
        "source_dialect",
        "session_parameters",
        "source_sql",
        "duckdb_version",
    }
)
VALUES_KEY: str = "values"
SETUP_KEY: str = "setup_sql"
CASE_SETUP_KEY: str = "setup"
PLACEHOLDER_OPENING: str = "{{"
PINNED_KEY: str = "pinned_parameters"
COMPILE_ERROR_KEY: str = "compile_error"
EXPECTED_ERROR_KEY: str = "expected_error"
EFFECT_KEY: str = "effect"
SNOWFLAKE_DIALECT: str = "snowflake"
EFFECT_FIELDS: frozenset[str] = frozenset({"statements", "probes", "parts"})
TABLES_PROBE: str = (
    "SELECT LOWER(table_name) AS name, LOWER(table_type) AS kind "
    "FROM information_schema.tables WHERE table_schema = CURRENT_SCHEMA() ORDER BY 1, 2"
)
COMMENTS_PROBE: str = (
    "SELECT '' AS name, comment AS description FROM information_schema.tables "
    "WHERE table_schema = CURRENT_SCHEMA() AND LOWER(table_name) = '{table}' "
    "AND comment IS NOT NULL "
    "UNION ALL SELECT LOWER(column_name), comment FROM information_schema.columns "
    "WHERE table_schema = CURRENT_SCHEMA() AND LOWER(table_name) = '{table}' "
    "AND comment IS NOT NULL ORDER BY 1, 2"
)
CONSTRAINTS_PROBE: str = (
    "SELECT LOWER(constraint_name) AS name, constraint_type, enforced "
    "FROM information_schema.table_constraints WHERE table_schema = CURRENT_SCHEMA() "
    "AND LOWER(table_name) = '{table}' AND LOWER(constraint_name) IN ({names}) ORDER BY 1"
)
STAGES_PROBE: str = (
    "SELECT LOWER(stage_name) AS name, stage_type, comment FROM information_schema.stages WHERE "
    "stage_schema = CURRENT_SCHEMA() AND LOWER(stage_name) IN ({names}) ORDER BY 1"
)
FILE_FORMATS_PROBE: str = (
    "SELECT LOWER(file_format_name) AS name, file_format_type, field_delimiter, skip_header, "
    "comment FROM information_schema.file_formats WHERE file_format_schema = CURRENT_SCHEMA() "
    "AND LOWER(file_format_name) IN ({names}) ORDER BY 1"
)
SEQUENCES_PROBE: str = (
    'SELECT LOWER(sequence_name) AS name, "START_VALUE", "INCREMENT", '
    '"NEXT_VALUE", "ORDERED", "COMMENT" '
    "FROM information_schema.sequences "
    "WHERE sequence_schema = CURRENT_SCHEMA() AND LOWER(sequence_name) IN ({names}) ORDER BY 1"
)
OPTIONAL_PENDING_KEYS: frozenset[str] = frozenset(
    {
        VALUES_KEY,
        SETUP_KEY,
        CASE_SETUP_KEY,
        PINNED_KEY,
        COMPILE_ERROR_KEY,
        EXPECTED_ERROR_KEY,
        EFFECT_KEY,
    }
)
EXPLAIN_PREFIX: str = "EXPLAIN USING TEXT "
COMPILE_FAILURE_SQLSTATE_CLASSES: frozenset[str] = frozenset({"0A", "42"})
SHOW_SESSION_PARAMETERS: str = "SHOW PARAMETERS IN SESSION"
PARAMETER_KEY_COLUMN: str = "key"
PARAMETER_VALUE_COLUMN: str = "value"
SESSION_DEFAULTS_FORMAT: int = 1
ARGUMENT_SEPARATOR: str = ","
PARENTHESIS_DEPTH: dict[str, int] = {"(": 1, ")": -1}
SCRATCH_FUNCTION_SUFFIX: str = "__sqlbabel_"
SCRATCH_HASH_LENGTH: int = 16
SCRATCH_NONCE_BYTES: int = 4
CREATE_FUNCTION_PATTERN: str = (
    r"CREATE FUNCTION (?P<name>[a-z_][a-z0-9_]*)\((?P<arguments>.*?)\)\s*RETURNS"
)
ROWS_OUTCOME: str = "rows"
ERROR_OUTCOME: str = "error"
TYPES_OUTCOME: str = "types"
ACCOUNT_ARGUMENT: str = "account"
WAREHOUSE_ARGUMENT: str = "warehouse"
SESSION_PARAMETERS_ARGUMENT: str = "session_parameters"
CREDENTIAL_CACHE_DEFAULTS: dict[str, bool] = {
    "client_store_temporary_credential": True,
    "oauth_enable_refresh_tokens": True,
}
MULTI_STATEMENT_FAILURE: tuple[int, str] = (100132, "P0000")
QUERY_ID_PATTERN: re.Pattern[str] = re.compile(
    r"\s*\(?(?:query id:\s*)?[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}\)?:?", re.IGNORECASE
)
ERROR_PREFIX_PATTERN: re.Pattern[str] = re.compile(r"^\d+ \([0-9A-Z]{5}\):\s*")
