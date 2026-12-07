//! The kind of a BigQuery error: a statement the dry run refuses does not compile, and a runtime error's kind is read from how its message starts.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::bigquery::profile::constants::{COMPILE_REASON, MESSAGE_KINDS};
use crate::results::models::RecordedFailure;

/// The kind of the recorded BigQuery error, `None` for a message no kind is known for.
pub(crate) fn bigquery_kind(failure: &RecordedFailure) -> Option<ErrorKind> {
    if failure.sqlstate.as_deref() == Some(COMPILE_REASON) {
        return Some(ErrorKind::Compilation);
    }
    let message = failure.message.as_deref()?;
    MESSAGE_KINDS
        .iter()
        .find(|(start, _)| message.starts_with(start))
        .map(|(_, kind)| *kind)
}
