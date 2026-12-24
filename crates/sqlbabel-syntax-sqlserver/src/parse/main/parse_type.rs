//! `parse_type`: one SQL Server data type on its own, as a column or cast names it.

use sqlbabel_syntax::DataType;

use crate::parse::_helpers::tree::cursor::Parser;
use crate::parse::errors::ParseError;
use crate::scan::main::scan::scan;
use crate::scan::models::{Token, TokenKind};

/// The data type `text` names, such as `NVARCHAR(MAX)`; anything after it, or a construct a statement keeps only as text, is an error.
pub fn parse_type(text: &str) -> Result<DataType, ParseError> {
    let tokens: Vec<Token> = scan(text);
    if let Some(fault) = tokens
        .iter()
        .find(|token| matches!(token.kind, TokenKind::Fault(_)))
    {
        return Err(ParseError {
            message: fault.value.clone(),
            position: fault.start,
            syntax: true,
        });
    }
    let mut parser: Parser<'_> = Parser::new(text, tokens);
    let data_type: DataType = parser
        .data_type()
        .map_err(|error| match parser.gaps.first() {
            Some(gap) => ParseError {
                message: format!(
                    "the type uses {}, which this parser keeps only as text",
                    gap.construct
                ),
                ..error
            },
            None => error,
        })?;
    if parser.peek().is_some() {
        return Err(parser.error());
    }
    Ok(data_type)
}
