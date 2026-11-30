//! The kind of a SQLite error: its extended result code and, for `SQLITE_ERROR` and the bare `SQLITE_CONSTRAINT`, its whole message or the start naming its argument.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::results::models::RecordedFailure;
use crate::sqlite::profile::constants::{
    CONSTRAINT_CODES, CONSTRAINT_FAILED, MESSAGE_KINDS, MESSAGE_START_KINDS, SQLITE_CONSTRAINT,
    SQLITE_ERROR, SQLITE_TOOBIG, TOOBIG_KIND,
};

/// The kind of the recorded SQLite error, `None` for one no kind is known for.
pub(crate) fn sqlite_kind(failure: &RecordedFailure) -> Option<ErrorKind> {
    match failure.errno? {
        SQLITE_TOOBIG => Some(TOOBIG_KIND),
        code if CONSTRAINT_CODES.contains(&code) => Some(ErrorKind::ConstraintViolation),
        SQLITE_CONSTRAINT if failure.message.as_deref() == Some(CONSTRAINT_FAILED) => {
            Some(ErrorKind::ConstraintViolation)
        }
        SQLITE_ERROR => {
            let message = failure.message.as_deref()?;
            MESSAGE_KINDS
                .iter()
                .find(|(whole, _)| *whole == message)
                .or_else(|| {
                    MESSAGE_START_KINDS
                        .iter()
                        .find(|(start, _)| message.starts_with(start))
                })
                .map(|(_, kind)| *kind)
        }
        _ => None,
    }
}
