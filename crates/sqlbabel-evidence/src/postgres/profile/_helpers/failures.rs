//! The kind of a PostgreSQL error: its SQLSTATE, for malformed input the type read, and for a date or time out of range or an unsupported feature the message.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::postgres::profile::constants::{
    DATETIME_RANGE_KINDS, DATETIME_RANGE_SQLSTATE, DATETIME_SYNTAX_SQLSTATE, INPUT_SYNTAX_MESSAGES,
    INPUT_SYNTAX_PREFIXES, INPUT_SYNTAX_SQLSTATE, INPUT_TYPE_KINDS, INPUT_TYPE_MARKER,
    SQLSTATE_KINDS, UNSUPPORTED_KINDS, UNSUPPORTED_SQLSTATE,
};
use crate::results::models::RecordedFailure;

/// The kind of the recorded PostgreSQL error, `None` for a SQLSTATE no kind is known for.
pub(crate) fn postgres_kind(failure: &RecordedFailure) -> Option<ErrorKind> {
    let sqlstate = failure.sqlstate.as_deref()?;
    let by_message = match sqlstate {
        DATETIME_RANGE_SQLSTATE => Some(DATETIME_RANGE_KINDS),
        UNSUPPORTED_SQLSTATE => Some(UNSUPPORTED_KINDS),
        _ => None,
    };
    if let Some(kinds) = by_message {
        let message = failure.message.as_deref()?;
        return kinds
            .iter()
            .find(|(start, _)| message.starts_with(start))
            .map(|(_, kind)| *kind);
    }
    if sqlstate == INPUT_SYNTAX_SQLSTATE || sqlstate == DATETIME_SYNTAX_SQLSTATE {
        let message = failure.message.as_deref()?;
        if let Some((_, kind)) = INPUT_SYNTAX_MESSAGES
            .iter()
            .find(|(whole, _)| *whole == message)
        {
            return Some(*kind);
        }
        if let Some((_, kind)) = INPUT_SYNTAX_PREFIXES
            .iter()
            .find(|(start, _)| message.starts_with(start))
        {
            return Some(*kind);
        }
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
