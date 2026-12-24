//! `parse_type`: one GoogleSQL data type on its own, as a column or cast names it.

use sqlbabel_syntax::DataType;

use crate::parse::_helpers::tree::cursor::Parser;
use crate::parse::errors::ParseError;
use crate::scan::main::scan::scan;

/// The data type `text` names, such as `STRUCT<a INT64, b ARRAY<STRING>>`; anything after it is an error.
pub fn parse_type(text: &str) -> Result<DataType, ParseError> {
    let mut parser: Parser<'_> = Parser::new(text, scan(text));
    let parsed: Result<DataType, ParseError> = parser.data_type();
    if let Some(too_deep) = parser.too_deep.take() {
        return Err(too_deep);
    }
    let data_type: DataType = parsed?;
    if parser.peek().is_some() {
        return Err(parser.error());
    }
    Ok(data_type)
}
