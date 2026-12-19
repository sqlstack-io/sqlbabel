//! The kind of a Databricks error: its error class, and for a malformed cast the type cast to.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::databricks::journal::constants::RECORDABLE_UNCLASSED_MESSAGES;
use crate::databricks::profile::constants::{
    CAST_INVALID_INPUT, CAST_TARGET_MARKER, CHECK_VIOLATION, ERROR_CLASS_FIELD, ERROR_CLASS_KINDS,
    MULTIPLE_MERGE_MATCHES, PARSER_DISAGREEMENT, TEXT_TARGET_KINDS, UNCLASSED_OPENING_KINDS,
};
use crate::results::models::RecordedFailure;

/// The kind of the recorded Databricks error, read from its error class, which a Unity Catalog message names after `ErrorClass=`, or, for a recordable message naming none, the message itself or how it opens; `None` for a class no kind is known for.
pub(crate) fn databricks_kind(failure: &RecordedFailure) -> Option<ErrorKind> {
    let message = failure.message.as_deref()?;
    if let Some((_, kind)) = RECORDABLE_UNCLASSED_MESSAGES
        .iter()
        .find(|(known, _)| *known == message)
    {
        return Some(*kind);
    }
    if let Some((_, kind)) = UNCLASSED_OPENING_KINDS
        .iter()
        .find(|(opening, _)| message.starts_with(opening))
    {
        return Some(*kind);
    }
    if message.starts_with(CHECK_VIOLATION) {
        return (failure.sqlstate.as_deref() == Some("23001"))
            .then_some(ErrorKind::ConstraintViolation);
    }
    let bracket = message.strip_prefix('[')?.split_once(']')?.0;
    if bracket == MULTIPLE_MERGE_MATCHES {
        return Some(ErrorKind::InvalidArgument);
    }
    if bracket == PARSER_DISAGREEMENT {
        return (failure.sqlstate.as_deref() == Some("42K0B"))
            .then_some(ErrorKind::TimeParserDisagreement);
    }
    let class = bracket
        .split_once(ERROR_CLASS_FIELD)
        .map_or(bracket, |(_, class)| class);
    let class = class.split_once('.').map_or(class, |(class, _)| class);
    if class == CAST_INVALID_INPUT {
        let target = message.split_once(CAST_TARGET_MARKER)?.1.split_once('"')?.0;
        return TEXT_TARGET_KINDS
            .iter()
            .find(|(start, _)| target.starts_with(start))
            .map(|(_, kind)| *kind);
    }
    ERROR_CLASS_KINDS
        .iter()
        .find(|(known, _)| *known == class)
        .map(|(_, kind)| *kind)
}
