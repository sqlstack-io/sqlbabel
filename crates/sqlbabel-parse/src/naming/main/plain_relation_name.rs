//! `plain_relation_name`: plain relation names whose spelling survives removing quotes.

use crate::naming::main::reserves_name::reserves_name;
use sqlbabel_syntax::Dialect;

/// Whether a decoded relation part is a plain ASCII name unchanged by unquoting under default case rules; `None` if keyword facts are unavailable.
pub fn plain_relation_name(name: &str, dialect: Dialect) -> Option<bool> {
    let reserved = reserves_name(name, dialect)?;
    let mut chars = name.bytes();
    let plain = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == b'_');
    let unchanged = match dialect {
        Dialect::Snowflake => !name.bytes().any(|c| c.is_ascii_lowercase()),
        Dialect::PostgreSQL => !name.bytes().any(|c| c.is_ascii_uppercase()),
        Dialect::DuckDB
        | Dialect::BigQuery
        | Dialect::SQLite
        | Dialect::ClickHouse
        | Dialect::Databricks
        | Dialect::SqlServer => true,
    };
    Some(plain && unchanged && !reserved)
}
