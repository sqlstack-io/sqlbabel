//! `written_calls`: the function calls a parsed statement writes, with their arguments as written.

use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::analysis::constants::UNTYPED;

/// Each function and aggregate call node in `tree`, nested ones included, by upper-case name and one `UNTYPED` family per argument as written; a lone `*`, as in `COUNT(*)`, is not an argument.
pub fn written_calls(tree: &Expression) -> Vec<(String, Vec<String>)> {
    let mut calls: Vec<(String, Vec<String>)> = Vec::new();
    for node in tree.dfs() {
        let (name, args) = match node {
            Expression::Function(call) => (&call.name, &call.args),
            Expression::AggregateFunction(call) => (&call.name, &call.args),
            _ => continue,
        };
        let written: usize = args
            .iter()
            .filter(|argument| !matches!(argument, Expression::Star(_)))
            .count();
        calls.push((name.to_ascii_uppercase(), vec![UNTYPED.to_owned(); written]));
    }
    calls
}
