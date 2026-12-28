//! One guarded parse for any dialect.

use sqlbabel_syntax::{CallMode, ComplexityGuardOptions, Dialect, Error, Expression, ParseOptions};

use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLocation;

pub(crate) fn parse_guarded(
    sql: &str,
    dialect: Dialect,
    max_call_depth: usize,
) -> Result<Vec<Expression>, ParseFailure> {
    sqlbabel_syntax_snowflake::parse_statements_with(
        sql,
        dialect,
        &guarded_options(max_call_depth),
        CallMode::FaithfulLocated,
    )
    .map_err(|error| failure(&error))
}

/// The shared parser's limits with `max_call_depth` nested function calls allowed.
pub(crate) fn guarded_options(max_call_depth: usize) -> ParseOptions {
    ParseOptions {
        complexity_guard: Some(ComplexityGuardOptions {
            max_function_call_depth: Some(max_call_depth),
            ..ComplexityGuardOptions::default()
        }),
    }
}

/// A shared-parser error as a failure with its location.
pub(crate) fn failure(error: &Error) -> ParseFailure {
    let location = match error {
        Error::Tokenize {
            line,
            column,
            start,
            end,
            ..
        }
        | Error::Parse {
            line,
            column,
            start,
            end,
            ..
        }
        | Error::Syntax {
            line,
            column,
            start,
            end,
            ..
        } => Some(SourceLocation {
            start: *start,
            end: *end,
            line: *line,
            column: *column,
        }),
        _ => None,
    };
    let message = match error {
        Error::Tokenize { message, .. }
        | Error::Parse { message, .. }
        | Error::Syntax { message, .. } => message.clone(),
        other => other.to_string(),
    };
    ParseFailure { message, location }
}

/// A dialect parser's refusal `message` at byte `position` of `text`.
pub(crate) fn located(text: &str, message: String, position: usize) -> ParseFailure {
    let start: usize = text
        .char_indices()
        .take_while(|(offset, _)| *offset < position)
        .count();
    ParseFailure {
        message,
        location: Some(
            sqlbabel_syntax::tokens::models::SourceLines::new(text).location(start, start),
        ),
    }
}
