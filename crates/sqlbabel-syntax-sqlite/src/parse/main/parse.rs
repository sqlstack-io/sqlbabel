//! `parse`: every statement of an SQLite input, or the error SQLite's parser reports.

use sqlbabel_syntax::{Expression, ExpressionWalk, Gap, Parsed};

use crate::parse::_helpers::tree::cursor::Parser;
use crate::parse::_helpers::tree::nodes::command;
use crate::parse::constants::{HALTED_GAP, MAX_TREE_DEPTH, TOO_DEEP};
use crate::parse::errors::ParseError;
use crate::scan::main::scan::scan;

/// Every statement of `sql`, each tree at most `MAX_TREE_DEPTH` deep; a gap becomes a `Command`.
pub fn parse(sql: &str) -> Result<Parsed, ParseError> {
    let mut parser: Parser<'_> = Parser::new(sql, scan(sql));
    let mut statements: Vec<Expression> = Vec::new();
    loop {
        while parser.eat_op("SEMI") {}
        if parser.peek().is_none() {
            return Ok(Parsed {
                statements,
                gaps: parser.gaps,
                ranges: Vec::new(),
            });
        }
        let first: usize = parser.at;
        let start: usize = parser.offset();
        parser.opaque = false;
        parser.halted = None;
        let statement: Result<Expression, ParseError> =
            parser
                .statement()
                .and_then(|statement| match parser.at_end() {
                    true => Ok(statement),
                    false => Err(parser.error()),
                });
        let halted: bool = parser.halted.is_some_and(|at| parser.at > at);
        match (statement, parser.pending.take()) {
            (Ok(_), Some((pending, _))) => return Err(pending),
            (Err(error), None) if halted && !error.guard => {
                statements.push(command(&sql[start..]));
                parser.gaps.push(Gap {
                    construct: HALTED_GAP,
                    start,
                    end: sql.len(),
                });
                return Ok(Parsed {
                    statements,
                    gaps: parser.gaps,
                    ranges: Vec::new(),
                });
            }
            (Err(error), Some((pending, next))) => {
                return Err(match parser.at > next {
                    true => pending,
                    false => error,
                });
            }
            (Err(error), None) => return Err(error),
            (Ok(statement), None) if statement.tree_depth() > MAX_TREE_DEPTH => {
                return Err(ParseError {
                    guard: true,
                    ..parser.error_with(TOO_DEEP, start, false)
                });
            }
            (Ok(statement), None) => statements.push(match parser.opaque {
                true => command(parser.text_from(first)),
                false => statement,
            }),
        }
    }
}
