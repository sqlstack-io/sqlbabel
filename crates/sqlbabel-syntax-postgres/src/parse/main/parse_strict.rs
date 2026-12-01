//! `parse_strict`: every statement of a PostgreSQL 18 input as written, refusing any error or uncovered byte.

use crate::parse::_helpers::tree::statements::parse_statements;
use crate::parse::errors::StrictFailure;
use crate::scan::main::uncovered::uncovered;
use sqlbabel_syntax::Parsed;

/// `parse`'s statements as written, a special call such as `TRIM ( LEADING x FROM y )` kept as a `KeywordCall` of its keywords, refused on any parse error, whatever its SQLSTATE, or uncovered byte.
pub fn parse_strict(sql: &str) -> Result<Parsed, StrictFailure> {
    let parsed: Parsed = parse_statements(sql, true).map_err(StrictFailure::Parse)?;
    match uncovered(sql) {
        Some(position) => Err(StrictFailure::Uncovered { position }),
        None => Ok(parsed),
    }
}
