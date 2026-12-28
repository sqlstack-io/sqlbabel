//! `parse_native`: strict parsing with the warehouse's own grammar.

use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::{Dialect, ParsedBatch as Parsed};
use sqlbabel_syntax_snowflake::modes::main::parse_located::parse_located;
use sqlbabel_syntax_snowflake::{StrictFailure, TokenizeFailure};

use crate::parsing::_helpers::guarded::{failure, guarded_options, located};
use crate::parsing::constants::MAX_FUNCTION_CALL_DEPTH;

/// Read statements in order without dialect fallback; check `gaps` for opaque SQL (byte ranges, unlike character-based failure locations).
pub fn parse_native(sql: &str, dialect: Dialect) -> Result<Parsed, ParseFailure> {
    #[cfg(any(
        feature = "bigquery",
        feature = "databricks",
        feature = "duckdb",
        feature = "postgres",
        feature = "sqlite"
    ))]
    macro_rules! read {
        ($parser:ident) => {
            $parser::parse_strict(sql)
                .map(Parsed::from)
                .map_err(|error| match error {
                    $parser::StrictFailure::Parse(error) => {
                        located(sql, error.message, error.position)
                    }
                    $parser::StrictFailure::Uncovered { position } => {
                        located(sql, "Input contains an uncovered byte".to_owned(), position)
                    }
                })
        };
    }
    match dialect {
        Dialect::Snowflake => parse_located(sql, &guarded_options(MAX_FUNCTION_CALL_DEPTH))
            .map(Parsed::from)
            .map_err(|error| match error {
                StrictFailure::Parse(error)
                | StrictFailure::Tokens(TokenizeFailure::Tokenizer(error)) => failure(&error),
                StrictFailure::Tokens(
                    ref error @ (TokenizeFailure::Uncovered { start, .. }
                    | TokenizeFailure::Overlap { start, .. }),
                ) => located(sql, error.to_string(), start),
            }),
        #[cfg(feature = "bigquery")]
        Dialect::BigQuery => read!(sqlbabel_syntax_bigquery),
        #[cfg(feature = "databricks")]
        Dialect::Databricks => read!(sqlbabel_syntax_databricks),
        #[cfg(feature = "duckdb")]
        Dialect::DuckDB => read!(sqlbabel_syntax_duckdb),
        #[cfg(feature = "postgres")]
        Dialect::PostgreSQL => read!(sqlbabel_syntax_postgres),
        #[cfg(feature = "sqlite")]
        Dialect::SQLite => read!(sqlbabel_syntax_sqlite),
        #[cfg(feature = "clickhouse")]
        Dialect::ClickHouse => sqlbabel_syntax_clickhouse::parse_strict(sql)
            .map(Parsed::from)
            .map_err(|error| located(sql, error.message, error.position)),
        #[cfg(feature = "sqlserver")]
        Dialect::SqlServer => sqlbabel_syntax_sqlserver::parse_strict(sql).map_err(
            |sqlbabel_syntax_sqlserver::StrictFailure::Parse(error)| {
                located(sql, error.message, error.position)
            },
        ),
        #[cfg(not(all(
            feature = "bigquery",
            feature = "databricks",
            feature = "duckdb",
            feature = "postgres",
            feature = "sqlite",
            feature = "clickhouse",
            feature = "sqlserver"
        )))]
        _ => Err(ParseFailure {
            message: format!("{} parser is not enabled", crate::dialect_name(dialect)),
            location: None,
        }),
    }
}
