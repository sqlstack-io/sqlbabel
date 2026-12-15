//! The kind of a BigQuery error: a statement the dry run refuses does not compile, a value a parameterized column's limit rejects violates a constraint, and another runtime error's kind is read from how its message starts.

use sqlbabel_diagnostics::failures::constants::EMPTY_REDUCTION;
use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::bigquery::profile::constants::{
    COLUMN_LIMIT_START, COMPILE_REASON, LIMIT_FRAGMENTS, LIMITED_TYPES, MESSAGE_KINDS,
};
use crate::results::models::RecordedFailure;

/// The kind of the recorded BigQuery error, `None` for a message no kind is known for.
pub(crate) fn bigquery_kind(failure: &RecordedFailure) -> Option<ErrorKind> {
    if failure.sqlstate.as_deref() == Some(COMPILE_REASON) {
        return Some(ErrorKind::Compilation);
    }
    let message = failure.message.as_deref()?;
    if failure.sqlstate.as_deref() == Some("invalidQuery") && message == EMPTY_REDUCTION {
        return Some(ErrorKind::InvalidArgument);
    }
    if column_limit(message) {
        return Some(ErrorKind::ConstraintViolation);
    }
    MESSAGE_KINDS
        .iter()
        .find(|(start, _)| message.starts_with(start))
        .map(|(_, kind)| *kind)
}

/// Whether `message` is `Field <name>: <TYPE>(<parameters>) has maximum length ...` or `... has precision ...`, of a limited type; other errors starting `Field `, such as of a missing struct field, are not.
fn column_limit(message: &str) -> bool {
    let Some((_, rest)) = message
        .strip_prefix(COLUMN_LIMIT_START)
        .and_then(|rest| rest.split_once(": "))
    else {
        return false;
    };
    LIMITED_TYPES
        .iter()
        .any(|limited| rest.strip_prefix(limited).is_some_and(limited_parameters))
}

/// Whether what follows a limited type in an error closes its parameters with a length or a precision.
fn limited_parameters(parameters: &str) -> bool {
    LIMIT_FRAGMENTS.iter().any(|fragment| {
        parameters
            .split_once(fragment)
            .is_some_and(|(digits, _)| !digits.contains(')'))
    })
}
