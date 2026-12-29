"""Where the form list and the feature catalogues live, and the values the list may use."""

from __future__ import annotations

FORM_LIST_DIRECTORY: str = "coverage/forms"
FORMS_FILE: str = "forms.toml"
SPELLINGS_FILE: str = "spellings.toml"
FEATURES_DIRECTORY: str = "features"
CATALOGUES: dict[str, str] = {
    "snowflake": "coverage/syntax/catalogue",
    "databricks": "coverage/syntax-databricks/catalogue",
    "bigquery": "coverage/syntax-bigquery/catalogue",
    "postgres": "coverage/syntax-postgres/catalogue",
    "clickhouse": "coverage/syntax-clickhouse/catalogue",
    "duckdb": "coverage/syntax-duckdb/catalogue",
}
ORIGINS: frozenset[str] = frozenset({"snowflake", "other_warehouses", "one_warehouse"})
TESTED_ON: frozenset[str] = frozenset({"duckdb", "duckdb_not_yet", "real", "match", "undecided"})
CURRENT_STATUS: str = "catalogued"
SHOWN_PROBLEMS: int = 40
