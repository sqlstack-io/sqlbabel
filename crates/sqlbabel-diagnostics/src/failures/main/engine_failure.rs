//! `engine_failure`: the kind of a DuckDB error message.

use crate::failures::constants::{
    CONSTRAINT_ERROR_PREFIX, DUCKDB_MESSAGE_KINDS, ERROR_TAG_PREFIX, RAISE_ID_MARKER,
    SNOWFLAKE_ERRORS, USER_RAISED_PREFIX,
};
use crate::failures::models::{DuckdbFailure, ErrorKind};

/// A building block's tagged Snowflake error when the message has one, else DuckDB's own kind.
pub fn engine_failure(message: &str) -> Option<DuckdbFailure> {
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
    DUCKDB_MESSAGE_KINDS
        .iter()
        .find(|(fragment, _)| message.contains(fragment))
        .map(|(_, kind)| DuckdbFailure {
            kind: *kind,
            snowflake: None,
        })
}
