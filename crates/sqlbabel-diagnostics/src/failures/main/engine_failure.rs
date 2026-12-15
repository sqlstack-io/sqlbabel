//! `engine_failure`: the kind of a DuckDB error message.

use crate::failures::constants::{
    CATALOG_ERROR_PREFIX, CATALOG_OBJECT_ENDINGS, CATALOG_OBJECT_MARKER, CONSTRAINT_ERROR_PREFIX,
    DUCKDB_MESSAGE_KINDS, EMPTY_REDUCTION, ERROR_FUNCTION_PREFIX, ERROR_TAG_PREFIX,
    RAISE_ID_MARKER, RAISED_MARKER_KINDS, SNOWFLAKE_ERRORS, TIME_PARSER_DISAGREEMENT,
    USER_RAISED_PREFIX,
};
use crate::failures::models::{DuckdbFailure, ErrorKind};

/// A building block's tagged Snowflake error when the message has one, else DuckDB's own kind.
pub fn engine_failure(message: &str) -> Option<DuckdbFailure> {
    if message.strip_prefix("Parameter Not Allowed Error: ") == Some(EMPTY_REDUCTION) {
        return Some(DuckdbFailure {
            kind: ErrorKind::InvalidArgument,
            snowflake: None,
        });
    }
    if message.starts_with(USER_RAISED_PREFIX) {
        return Some(DuckdbFailure {
            kind: ErrorKind::UserRaised,
            snowflake: None,
        });
    }
    if let Some((_, tagged)) = message.split_once(ERROR_TAG_PREFIX) {
        let errno = tagged
            .split([':', RAISE_ID_MARKER])
            .next()
            .unwrap_or_default();
        return SNOWFLAKE_ERRORS
            .iter()
            .find(|(code, _)| code.errno.to_string() == errno)
            .map(|(code, kind)| DuckdbFailure {
                kind: *kind,
                snowflake: Some(*code),
            });
    }
    if message.starts_with(CONSTRAINT_ERROR_PREFIX) {
        return Some(DuckdbFailure {
            kind: ErrorKind::ConstraintViolation,
            snowflake: None,
        });
    }
    if let Some(rest) = message.strip_prefix(CATALOG_ERROR_PREFIX) {
        let line = rest.lines().next().unwrap_or_default();
        if !line.contains(CATALOG_OBJECT_MARKER) {
            return None;
        }
        return CATALOG_OBJECT_ENDINGS
            .iter()
            .find(|(ending, _)| line.ends_with(ending))
            .map(|(_, kind)| DuckdbFailure {
                kind: *kind,
                snowflake: None,
            });
    }
    let raised = message.strip_prefix(ERROR_FUNCTION_PREFIX);
    if raised == Some(TIME_PARSER_DISAGREEMENT) {
        return Some(DuckdbFailure {
            kind: ErrorKind::TimeParserDisagreement,
            snowflake: None,
        });
    }
    RAISED_MARKER_KINDS
        .iter()
        .chain(DUCKDB_MESSAGE_KINDS)
        .find(|(fragment, _)| raised.is_some_and(|raised| raised.starts_with(fragment)))
        .or_else(|| {
            DUCKDB_MESSAGE_KINDS
                .iter()
                .find(|(fragment, _)| message.contains(fragment))
        })
        .map(|(_, kind)| DuckdbFailure {
            kind: *kind,
            snowflake: None,
        })
}
