//! `parse_type`: a type name as PostgreSQL's `typeStringToTypeName` reads it.

use sqlbabel_syntax::DataType;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::errors::ParseError;
use crate::scan::main::scan::scan;

/// The type `text` names, grammar only, as `typeStringToTypeName` reads it; SETOF gives 42601.
pub fn parse_type(text: &str) -> Result<DataType, ParseError> {
    let mut parser: Parser<'_> = Parser::new(text, scan(text));
    let setof: bool = parser.kw("setof");
    let data_type: Parsing<DataType> = parser.typename();
    let data_type: DataType = parser.unless_too_deep(data_type)?;
    if parser.peek().is_some() {
        return Err(parser.error());
    }
    if parser.opaque || setof {
        return Err(ParseError {
            message: format!("invalid type name \"{}\"", text.trim()),
            position: 0,
            syntax: true,
            guard: false,
        });
    }
    Ok(data_type)
}
