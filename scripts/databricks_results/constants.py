"""Journal fields and the subset of pending cases a statement API session can run."""

import re

RECORDER_HELP: str = (
    "Record reviewed Databricks pending JSON files for sqlbabel import-databricks. "
    "Use DATABRICKS_HOST, DATABRICKS_WAREHOUSE_ID, DATABRICKS_CLIENT_ID and "
    "DATABRICKS_CLIENT_SECRET on an isolated warehouse. This executes the supplied SQL, "
    "may start the warehouse and does not stop it. Queries must be self-contained. "
    "Table DML effects run in a new schema per case, dropped after its probes. "
    "Session changes, temporal rows and multi-chunk results are unsupported. "
    "Keep the journal private: it contains result data and server errors."
)
DEFAULTS: dict[str, object] = {
    "ANSI_MODE": True,
    "TIMEZONE": "UTC",
    "LEGACY_TIME_PARSER_POLICY": "CORRECTED",
}
DEFAULTS_SQL: str = "SELECT current_version().dbsql_version, current_timezone(), collation('x')"
SETTINGS_SQL: str = "SET -v"
UTC_ZONES: tuple[str, ...] = ("UTC", "Etc/UTC")
REQUIRED: dict[str, str] = {"ANSI_MODE": "true", "LEGACY_TIME_PARSER_POLICY": "CORRECTED"}
MUTATION: re.Pattern[str] = re.compile(
    r"\b(?:INSERT|DELETE|MERGE|UPDATE|COPY|CREATE|DROP|ALTER|REPLACE\s+TABLE|CALL|EXECUTE)\b", re.I
)
UNSUPPORTED: tuple[str, ...] = ("setup_sql", "bindings", "clock", "session_parameters")
COLUMN_FIELDS: tuple[str, ...] = ("name", "type_name", "type_text", "type_precision", "type_scale")
QUERY: re.Pattern[str] = re.compile(r"\s*(?:SELECT|VALUES)\b", re.I)
LITERAL: str = r"(?:NULL|TRUE|FALSE|[-+]?\d+(?:\.\d+)?(?:E[-+]?\d+)?|'(?:[^'\\]|'')*')"
CELL: str = rf"(?:{LITERAL}|CAST\(\s*{LITERAL}\s+AS\s+\w+(?:\(\d+,\s*\d+\))?\s*\))"
VALUES_ROW: str = rf"\(\s*{CELL}(?:\s*,\s*{CELL})*\s*\)"
INLINE: re.Pattern[str] = re.compile(
    r"\s*WITH\s+(\w+)\s+AS\s*\(\s*SELECT\s+\*\s+FROM\s+VALUES\s+"
    rf"({VALUES_ROW}(?:\s*,\s*{VALUES_ROW})*\s+AS\s+\w+"
    r"(?:\s*\(\s*\w+(?:\s*,\s*\w+)*\s*\))?)\s*\)"
    r"\s*SELECT\s+(.+)\s+FROM\s+\1(?:\s+ORDER\s+BY\s+\w+)?\s*",
    re.I | re.S,
)
PROBE: re.Pattern[str] = re.compile(
    r"\s*SELECT\s+\*\s+FROM\s+(`?)(\w+)\1(?:\s+ORDER\s+BY\s+ALL)?\s*", re.I
)
RELATION: re.Pattern[str] = re.compile(
    r"\b(?:FROM|JOIN|TABLE|WITH|LATERAL|USING|PIVOT|UNPIVOT|DESCRIBE|SHOW|LIKE|CLONE|REFERENCES|IDENTIFIER)\b",
    re.I,
)
MERGE_SOURCE: re.Pattern[str] = re.compile(
    r"\s+(?:AS\s+\w+\s+)?USING\s+(`?)(\w+)\1\s+(?:AS\s+\w+\s+)?ON\s+", re.I
)
MERGE: str = "MERGE"
WRITE: re.Pattern[str] = re.compile(
    r"\s*(CREATE\s+TABLE|INSERT\s+INTO|UPDATE|DELETE\s+FROM|MERGE\s+INTO)\s+"
    r"(`?)([a-z_]\w*)\2(?=\s|\()(?!\s*\.)",
    re.I | re.ASCII,
)
EXTERNAL: re.Pattern[str] = re.compile(
    r";|--|/\*|\b(?:LOCATION|EXTERNAL|TEMPORARY|USE|SETTINGS|READ_FILES|"
    r"REMOTE_QUERY|QUERY|REFLECT|SECRET|HTTP_REQUEST|AI_QUERY|JAVA_METHOD)\b",
    re.I,
)
SOURCE: str = "databricks"
EFFECT: str = "effect"
CREATE: str = "CREATE"
ROW_COUNT: str = "num_affected_rows"
