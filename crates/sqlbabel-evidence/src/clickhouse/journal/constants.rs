//! How the ClickHouse recording tool writes its journals.

/// The client every ClickHouse journal was recorded through.
pub const CLICKHOUSE_CONNECTOR: &str = "HTTP, JSONCompactEachRowWithNamesAndTypes, text cells, each DateTime as its instant in UTC (date_time_output_format=iso)";
/// What names the importer in the results it writes.
pub const IMPORTER: &str = "sqlbabel import-clickhouse";
/// The journal state of a statement that returned rows.
pub const SUCCEEDED: &str = "SUCCEEDED";
/// The journal state of a statement that raised an error.
pub const FAILED: &str = "FAILED";
/// The error codes that are a case's outcome besides those a kind is known for: ILLEGAL_COLUMN, NOT_IMPLEMENTED and INCORRECT_DATA. Any other, such as a timeout, memory, cancellation or access, depends on the server or session, not the case.
pub const OTHER_OUTCOME_CODES: &[i64] = &[44, 48, 117];
/// The client every ClickHouse effect journal was recorded through.
pub const CLICKHOUSE_EFFECT_CONNECTOR: &str = "HTTP, one statement per request in a fresh database, written_rows from X-ClickHouse-Summary, probes as JSONCompactEachRowWithNamesAndTypes text cells";
/// Statement types whose `written_rows` is the rows the statement stored, which DuckDB counts too; ClickHouse counts no other statement's rows.
pub const COUNTED_COMMANDS: &[&str] = &["INSERT", "CREATE TABLE AS"];
