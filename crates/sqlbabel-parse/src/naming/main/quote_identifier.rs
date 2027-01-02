//! `quote_identifier`: delimit one name, not a dotted path.

use sqlbabel_syntax::Dialect;

/// Quote and escape one decoded path part, preserving case. BigQuery accepts escaped backticks in intermediate aliases but rejects them in result field names.
pub fn quote_identifier(name: &str, dialect: Dialect) -> String {
    match dialect {
        Dialect::SqlServer => format!("[{}]", name.replace(']', "]]")),
        Dialect::Databricks => format!("`{}`", name.replace('`', "``")),
        Dialect::BigQuery | Dialect::ClickHouse => {
            let escaped = name.replace('\\', "\\\\").replace('`', "\\`");
            format!("`{escaped}`")
        }
        Dialect::Snowflake | Dialect::PostgreSQL | Dialect::DuckDB | Dialect::SQLite => {
            format!("\"{}\"", name.replace('"', "\"\""))
        }
    }
}
