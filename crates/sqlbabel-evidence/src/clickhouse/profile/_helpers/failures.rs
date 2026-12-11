//! The kind of a ClickHouse error: its code, and for text a type does not read the type its message names.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::clickhouse::profile::_helpers::type_names::{base_name, canonical_type};
use crate::clickhouse::profile::constants::{
    BOOL_TYPE, CODE_KINDS, DATE_TYPES, NUMBER_TYPES, PARSE_TEXT_CODE, PARSE_TEXT_START,
    PARSE_TEXT_TYPE_MARKER, TIMESTAMP_TYPES,
};
use crate::results::models::RecordedFailure;

/// The kind of the recorded ClickHouse error, `None` for a code no kind is known for.
pub(crate) fn clickhouse_kind(failure: &RecordedFailure) -> Option<ErrorKind> {
    let code = failure.errno?;
    if code == PARSE_TEXT_CODE {
        return parse_text_kind(failure.message.as_deref()?);
    }
    CODE_KINDS
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, kind)| *kind)
}

/// The kind of `Cannot parse string '…' as <Type>: …` by the type read.
fn parse_text_kind(message: &str) -> Option<ErrorKind> {
    let read = message
        .strip_prefix(PARSE_TEXT_START)?
        .split_once(PARSE_TEXT_TYPE_MARKER)?
        .1;
    let type_name = read
        .split_once(':')
        .map_or(read, |(type_name, _)| type_name);
    let canonical = canonical_type(type_name);
    let base = base_name(&canonical);
    if NUMBER_TYPES.contains(&base) {
        return Some(ErrorKind::NumberText);
    }
    if DATE_TYPES.contains(&base) {
        return Some(ErrorKind::DateText);
    }
    if TIMESTAMP_TYPES.contains(&base) {
        return Some(ErrorKind::TimestampText);
    }
    (base == BOOL_TYPE).then_some(ErrorKind::BooleanText)
}
