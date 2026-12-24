//! `parse_type`: one standalone data type, read in its dialect's grammar.

use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::{DataType, Dialect};

use crate::parsing::_helpers::guarded::{failure, guarded_options};
use crate::parsing::constants::MAX_FUNCTION_CALL_DEPTH;

/// The data type `text` names in `dialect`, such as `NUMBER(38, 0)` or `STRUCT<a INT64>`, read by the dialect's own parser when its feature is on and by the shared parser otherwise; text after the type is an error, except one semicolon the shared parser allows.
pub fn parse_type(text: &str, dialect: Dialect) -> Result<DataType, ParseFailure> {
    match dialect {
        #[cfg(feature = "bigquery")]
        Dialect::BigQuery => sqlbabel_syntax_bigquery::parse_type(text)
            .map_err(|error| located(text, error.message, error.position)),
        #[cfg(feature = "clickhouse")]
        Dialect::ClickHouse => sqlbabel_syntax_clickhouse::parse_type(text)
            .map_err(|error| located(text, error.message, error.position)),
        #[cfg(feature = "databricks")]
        Dialect::Databricks => sqlbabel_syntax_databricks::parse_type(text)
            .map_err(|error| located(text, error.message, error.position)),
        #[cfg(feature = "postgres")]
        Dialect::PostgreSQL => sqlbabel_syntax_postgres::parse_type(text)
            .map_err(|error| located(text, error.message, error.position)),
        #[cfg(feature = "sqlserver")]
        Dialect::SqlServer => sqlbabel_syntax_sqlserver::parse_type(text)
            .map_err(|error| located(text, error.message, error.position)),
        _ => sqlbabel_syntax_snowflake::parse_type(
            text,
            dialect,
            &guarded_options(MAX_FUNCTION_CALL_DEPTH),
        )
        .map_err(|error| failure(&error)),
    }
}

#[cfg(any(
    feature = "bigquery",
    feature = "clickhouse",
    feature = "databricks",
    feature = "postgres",
    feature = "sqlserver"
))]
/// A dialect parser's refusal `message` at byte `position` of `text`.
fn located(text: &str, message: String, position: usize) -> ParseFailure {
    let start: usize = text
        .char_indices()
        .take_while(|(offset, _)| *offset < position)
        .count();
    ParseFailure {
        message,
        location: Some(
            sqlbabel_syntax::tokens::models::SourceLines::new(text).location(start, start),
        ),
    }
}
