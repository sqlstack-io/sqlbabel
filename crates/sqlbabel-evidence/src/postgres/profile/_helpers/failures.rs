//! The kind of a PostgreSQL error: its SQLSTATE, and for malformed input the type read.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::postgres::profile::constants::{
    INPUT_SYNTAX_SQLSTATE, INPUT_TYPE_KINDS, INPUT_TYPE_MARKER, SQLSTATE_KINDS,
};
use crate::results::models::RecordedFailure;

/// The kind of the recorded PostgreSQL error, `None` for a SQLSTATE no kind is known for.
pub(crate) fn postgres_kind(failure: &RecordedFailure) -> Option<ErrorKind> {
    let sqlstate = failure.sqlstate.as_deref()?;
    if sqlstate == INPUT_SYNTAX_SQLSTATE {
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
