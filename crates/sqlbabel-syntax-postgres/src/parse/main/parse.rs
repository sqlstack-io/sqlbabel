//! `parse`: every statement of a PostgreSQL 18 input, or the error PostgreSQL's parser reports.

use crate::parse::_helpers::tree::statements::parse_statements;
use crate::parse::errors::ParseError;
use sqlbabel_syntax::Parsed;

/// Every statement of `sql` as gram.y lowers it, a special call such as `TRIM ( LEADING x FROM y )` becoming the function it calls, here `ltrim(y, x)`; a statement holding a construct the shared tree lacks is a `Command`.
pub fn parse(sql: &str) -> Result<Parsed, ParseError> {
    parse_statements(sql, false)
}
