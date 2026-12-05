//! `written_calls`: the function calls a parsed statement writes, with their arguments as written.

use sqlbabel_syntax::{Expression, ExpressionWalk, Parsed};

/// The family a call's argument records when no conversion typed it.
pub const UNTYPED: &str = "untyped";

/// The one statement `parsed` holds when the parser read it whole, with nothing kept outside the tree; `None` otherwise.
pub fn whole_statement<E>(parsed: Result<Parsed, E>) -> Option<Expression> {
    let parsed = parsed.ok().filter(|parsed| parsed.gaps.is_empty())?;
    let mut statements = parsed.statements.into_iter();
    match (statements.next(), statements.next()) {
        (Some(statement), None) => Some(statement),
        _ => None,
    }
}

/// Each function and aggregate call node in `tree`, nested ones included, by upper-case name and one `UNTYPED` family per argument as written; a lone `*`, as in `COUNT(*)`, is not an argument.
pub fn written_calls(tree: &Expression) -> Vec<(String, Vec<String>)> {
    tree.dfs()
        .filter_map(|node| match node {
            Expression::Function(call) => Some((&call.name, &call.args)),
            Expression::AggregateFunction(call) => Some((&call.name, &call.args)),
            _ => None,
        })
        .map(|(name, args)| {
            let written = args
                .iter()
                .filter(|argument| !matches!(argument, Expression::Star(_)))
                .map(|_| UNTYPED.to_owned())
                .collect();
            (name.to_ascii_uppercase(), written)
        })
        .collect()
}
