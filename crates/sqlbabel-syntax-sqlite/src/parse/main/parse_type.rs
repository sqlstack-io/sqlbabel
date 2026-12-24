//! `parse_type`: one SQLite type name on its own, as `CAST ... AS` reads it.

use sqlbabel_syntax::DataType;

use crate::parse::_helpers::tree::cursor::Parser;
use crate::parse::errors::ParseError;
use crate::scan::main::scan::scan;

/// The type `text` names, such as `VARCHAR(20)` or `UNSIGNED BIG INT`, any words SQLite keeps as written; empty text, a NUL character or anything after the name is an error.
pub fn parse_type(text: &str) -> Result<DataType, ParseError> {
    if let Some(position) = text.find('\0') {
        return Err(ParseError {
            message: "a NUL character ends the type text".to_owned(),
            position,
            syntax: true,
            guard: false,
        });
    }
    let mut parser: Parser<'_> = Parser::new(text, scan(text));
    let data_type: DataType = parser.type_token()?;
    if parser.at == 0 || parser.peek().is_some() {
        return Err(parser.error());
    }
    Ok(data_type)
}
