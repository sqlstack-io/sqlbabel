//! `parse`: every statement of a PostgreSQL 18 input, or the error PostgreSQL's parser reports.

use sqlbabel_syntax::Expression;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::command;
use crate::parse::errors::ParseError;
use crate::scan::main::scan::scan;
use sqlbabel_syntax::Parsed;

/// Every statement of `sql` as gram.y lowers it, a special call such as `TRIM ( LEADING x FROM y )` becoming the function it calls, here `ltrim(y, x)`; a statement holding a construct the shared tree lacks is a `Command`.
pub fn parse(sql: &str) -> Result<Parsed, ParseError> {
    parse_as(sql, false)
}

/// Every statement of `sql`; when `written`, a special call written with keywords stays a `KeywordCall` of them.
pub(crate) fn parse_as(sql: &str, written: bool) -> Result<Parsed, ParseError> {
    let mut parser: Parser<'_> = Parser::new(sql, scan(sql));
    parser.written = written;
    let mut statements: Vec<Expression> = Vec::new();
    loop {
        while parser.eat_char(';') {}
        if parser.peek().is_none() {
            return Ok(Parsed {
                statements,
                gaps: parser.gaps,
            });
        }
        let first: usize = parser.at;
        parser.opaque = false;
        let statement: Parsing<Expression> = parser.statement();
        let statement: Expression = parser.unless_too_deep(statement)?;
        parser.within_tree_depth(&statement)?;
        if !(parser.peek().is_none() || parser.is_char(';')) {
            return Err(parser.error());
        }
        let start: usize = parser.tokens[first].start;
        let end: usize = parser.tokens[parser.at - 1].end;
        statements.push(match parser.opaque {
            true => command(&sql[start..end]),
            false => statement,
        });
    }
}
