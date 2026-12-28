//! `quote_identifier`: delimit one name, not a dotted path.

use sqlbabel_syntax::Dialect;

/// Quote and escape one valid decoded identifier part, preserving case. Quote dotted paths one part at a time.
///
/// Quoting does not validate result field names. BigQuery accepts an escaped backtick
/// in an intermediate alias but rejects it in the final schema. Give the column a
/// valid name in the outer `SELECT`:
///
/// ```sql
/// -- Returns 4 in safe_name.
/// WITH src AS (SELECT 4 AS `a\`b`) SELECT `a\`b` AS safe_name FROM src;
///
/// -- Fails with "Invalid field name" because SELECT * keeps the alias.
/// WITH src AS (SELECT 4 AS `a\`b`) SELECT * FROM src;
/// ```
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
