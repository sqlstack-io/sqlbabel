//! `resolved_column_name`: the spelling of a column at definition time.

use sqlbabel_syntax::Dialect;

/// Default stored spelling of a valid decoded column name within the engine’s length limit, even when lookup ignores case.
pub fn resolved_column_name(name: &str, quoted: bool, dialect: Dialect) -> String {
    match (dialect, quoted) {
        (Dialect::Snowflake, false) => name.to_ascii_uppercase(),
        (Dialect::PostgreSQL, false) => name.to_ascii_lowercase(),
        _ => name.to_owned(),
    }
}
