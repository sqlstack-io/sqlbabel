//! `whole_statement`: the one statement a parse read whole.

use sqlbabel_syntax::{Expression, Parsed};

/// The one statement `parsed` holds when the parser read it whole, with nothing kept outside the tree; `None` otherwise.
pub fn whole_statement<E>(parsed: Result<Parsed, E>) -> Option<Expression> {
    let parsed: Parsed = match parsed {
        Ok(parsed) if parsed.gaps.is_empty() => parsed,
        _ => return None,
    };
    let mut statements = parsed.statements.into_iter();
    match (statements.next(), statements.next()) {
        (Some(statement), None) => Some(statement),
        _ => None,
    }
}
