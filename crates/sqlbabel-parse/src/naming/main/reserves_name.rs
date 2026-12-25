//! `reserves_name`: whether a dialect refuses a word as a relation name unless it is quoted.

use sqlbabel_syntax::Dialect;

#[cfg(feature = "bigquery")]
use crate::naming::constants::BIGQUERY_TABLE_OPERATORS;
#[cfg(any(feature = "duckdb", feature = "bigquery"))]
use crate::naming::constants::VALUES;
use crate::naming::constants::{
    CLICKHOUSE_INSERT_WORDS, DATABRICKS_SQLBABEL_REFUSED, SNOWFLAKE_FROM_KEYWORDS,
    SNOWFLAKE_SQLBABEL_REFUSED,
};
#[cfg(feature = "sqlite")]
use crate::naming::constants::{SQLITE_IF, SQLITE_NAME_TOKENS};

/// Whether `word`, in any case, must be quoted in each part of a relation name in `dialect`, because the engine or SQLBabel's parser for it refuses the word bare; `None` when that dialect's feature is off.
pub fn reserves_name(word: &str, dialect: Dialect) -> Option<bool> {
    let upper: String = word.to_ascii_uppercase();
    let upper: &str = upper.as_str();
    match dialect {
        Dialect::Snowflake => Some(
            SNOWFLAKE_FROM_KEYWORDS.contains(&upper)
                || SNOWFLAKE_SQLBABEL_REFUSED.contains(&upper)
                || sqlbabel_syntax_snowflake::is_reserved_keyword(upper),
        ),
        Dialect::ClickHouse => Some(CLICKHOUSE_INSERT_WORDS.contains(&upper)),
        Dialect::Databricks => Some(DATABRICKS_SQLBABEL_REFUSED.contains(&upper)),
        #[cfg(feature = "duckdb")]
        Dialect::DuckDB => Some(upper == VALUES || duckdb_reserves(upper)),
        #[cfg(feature = "postgres")]
        Dialect::PostgreSQL => Some(postgres_reserves(&word.to_ascii_lowercase())),
        #[cfg(feature = "sqlite")]
        Dialect::SQLite => Some(
            upper == SQLITE_IF
                || sqlbabel_syntax_sqlite::keyword(upper).is_some_and(|keyword| {
                    !keyword.fallback && !SQLITE_NAME_TOKENS.contains(&keyword.token)
                }),
        ),
        #[cfg(feature = "sqlserver")]
        Dialect::SqlServer => Some(sqlbabel_syntax_sqlserver::is_reserved(upper)),
        #[cfg(feature = "bigquery")]
        Dialect::BigQuery => Some(
            upper == VALUES
                || BIGQUERY_TABLE_OPERATORS.contains(&upper)
                || sqlbabel_syntax_bigquery::keywords::main::is_reserved::is_reserved(upper),
        ),
        #[cfg(not(feature = "duckdb"))]
        Dialect::DuckDB => None,
        #[cfg(not(feature = "postgres"))]
        Dialect::PostgreSQL => None,
        #[cfg(not(feature = "sqlite"))]
        Dialect::SQLite => None,
        #[cfg(not(feature = "sqlserver"))]
        Dialect::SqlServer => None,
        #[cfg(not(feature = "bigquery"))]
        Dialect::BigQuery => None,
    }
}

#[cfg(feature = "duckdb")]
/// Reserved, or a function or type keyword that is not also a column name keyword, which DuckDB's `ColId` takes.
fn duckdb_reserves(upper: &str) -> bool {
    let classes = sqlbabel_syntax_duckdb::classify(upper);
    classes.reserved
        || ((classes.func_name || classes.type_name) && !classes.column_name && !classes.unreserved)
}

#[cfg(feature = "postgres")]
/// Reserved or a function-or-type keyword: the categories PostgreSQL's `ColId` leaves out.
fn postgres_reserves(lower: &str) -> bool {
    use sqlbabel_syntax_postgres::keywords::models::KeywordCategory;
    sqlbabel_syntax_postgres::keywords::main::keyword::keyword(lower).is_some_and(|keyword| {
        matches!(
            keyword.category,
            KeywordCategory::Reserved | KeywordCategory::TypeFuncName
        )
    })
}
