//! The words each dialect treats differently from its keyword tables when they name a relation.

/// SQLite tokens its grammar accepts as a name although `%fallback ID` leaves them out.
pub const SQLITE_NAME_TOKENS: [&str; 5] = ["JOIN_KW", "FILTER", "OVER", "WINDOW", "INDEXED"];

/// The SQLite keyword that falls back to a name yet opens `CREATE TABLE IF NOT EXISTS`.
pub const SQLITE_IF: &str = "IF";

/// Snowflake's join words, which it refuses as a table name although it does not fully reserve them.
pub const SNOWFLAKE_FROM_KEYWORDS: [&str; 10] = [
    "ASOF", "CROSS", "FULL", "INNER", "JOIN", "LATERAL", "LEFT", "NATURAL", "RIGHT", "USING",
];

/// The word Databricks reads as a lateral relation before a bare alias or a join's condition, so refuses as a table name.
pub const DATABRICKS_FROM_KEYWORDS: [&str; 1] = ["LATERAL"];

/// BigQuery's table operators, which it refuses as a table name beside its reserved keywords.
pub const BIGQUERY_TABLE_OPERATORS: [&str; 2] = ["GRAPH_TABLE", "MATCH_RECOGNIZE"];

/// The words ClickHouse's `INSERT INTO [TABLE] [FUNCTION]` reads before the table, so refuses as one.
pub const CLICKHOUSE_INSERT_WORDS: [&str; 2] = ["FUNCTION", "TABLE"];
