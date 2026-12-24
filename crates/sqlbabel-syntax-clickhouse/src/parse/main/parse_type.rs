//! `parse_type`: one ClickHouse data type on its own, as a column or cast names it.

use sqlbabel_syntax::{DataType, Expression, ExpressionWalk};

use crate::parse::_helpers::tree::cursor::Parser;
use crate::parse::constants::MAX_TREE_DEPTH;
use crate::parse::errors::ParseError;
use crate::scan::main::scan::scan;

/// The data type `text` names, such as `Nullable(String)`; anything after it, or what a statement holding it would refuse or keep only as text, is an error.
pub fn parse_type(text: &str) -> Result<DataType, ParseError> {
    let mut parser: Parser<'_> = Parser::new(text, scan(text));
    let parsed: Result<DataType, ParseError> = parser.data_type();
    if let Some(too_deep) = parser.too_deep.take() {
        return Err(too_deep);
    }
    let data_type: DataType = parsed?;
    parser.check_hex_escapes(0)?;
    if parser.peek().is_some() {
        return Err(parser.error());
    }
    if parser.opaque {
        return Err(parser.error_with(
            &format!(
                "the type uses {}, which this parser keeps only as text",
                parser.gaps.last().map_or("syntax", |gap| gap.construct)
            ),
            false,
        ));
    }
    let tree: Expression = Expression::DataType(data_type);
    if tree.tree_depth() > MAX_TREE_DEPTH {
        return Err(parser.error_with("Maximum parse depth exceeded", false));
    }
    match tree {
        Expression::DataType(data_type) => Ok(data_type),
        _ => Err(parser.error()),
    }
}
