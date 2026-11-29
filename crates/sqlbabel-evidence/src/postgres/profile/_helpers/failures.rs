//! The kind of a PostgreSQL error: its SQLSTATE, for malformed input the type read, and for a date or time out of range the message.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::postgres::profile::constants::{
    DATETIME_RANGE_KINDS, DATETIME_RANGE_SQLSTATE, DATETIME_SYNTAX_SQLSTATE,
    INPUT_SYNTAX_SQLSTATE, INPUT_TYPE_KINDS, INPUT_TYPE_MARKER, SQLSTATE_KINDS,
};
use crate::results::models::RecordedFailure;

/// The kind of the recorded PostgreSQL error, `None` for a SQLSTATE no kind is known for.
pub(crate) fn postgres_kind(failure: &RecordedFailure) -> Option<ErrorKind> {
    let sqlstate = failure.sqlstate.as_deref()?;
    if sqlstate == DATETIME_RANGE_SQLSTATE {
        let message = failure.message.as_deref()?;
        return DATETIME_RANGE_KINDS
            .iter()
            .find(|(start, _)| message.starts_with(start))
            .map(|(_, kind)| *kind);
    }
    if sqlstate == INPUT_SYNTAX_SQLSTATE || sqlstate == DATETIME_SYNTAX_SQLSTATE {
        let message = failure.message.as_deref()?;
        let target = message.split_once(INPUT_TYPE_MARKER)?.1.split_once(':')?.0;
        return INPUT_TYPE_KINDS
            .iter()
            .find(|(name, _)| *name == target)
            .map(|(_, kind)| *kind);
    }
    SQLSTATE_KINDS
        .iter()
        .find(|(known, _)| *known == sqlstate)
        .map(|(_, kind)| *kind)
}
