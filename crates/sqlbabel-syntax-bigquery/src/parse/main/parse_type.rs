//! `parse_type`: one GoogleSQL data type on its own, as a column or cast names it.

use sqlbabel_syntax::{DataType, Expression};

use crate::parse::_helpers::tree::cursor::Parser;
use crate::parse::_helpers::tree::depth::within_tree_depth;
use crate::parse::errors::ParseError;
use crate::scan::main::scan::scan;

/// The data type `text` names, such as `STRUCT<a INT64, b ARRAY<STRING>>`; anything after it, or what a statement holding it would refuse or keep only as text, is an error.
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
    let start: usize = parser.tokens.first().map_or(0, |token| token.start);
    if parser.opaque {
        return Err(parser.error_with(
            &format!(
                "the type uses {}, which this parser keeps only as text",
                parser.gaps.last().map_or("syntax", |gap| gap.construct)
            ),
            start,
            false,
        ));
    }
    match within_tree_depth(Expression::DataType(data_type), start)? {
        Expression::DataType(data_type) => Ok(data_type),
        _ => Err(parser.error()),
    }
}
