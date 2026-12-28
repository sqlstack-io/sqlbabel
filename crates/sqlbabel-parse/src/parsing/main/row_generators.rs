//! `row_generators`: recognized sequence-producing inputs of native queries.

use crate::parsing::_helpers::generators::generates;
use sqlbabel_syntax::{Dialect, Expression, ExpressionWalk, ParsedBatch};

/// FROM and JOIN items (aliases included) with known generator syntax in the native parse dialect, without checking types or binding; `None` for gaps, empty if none recognized.
pub fn row_generators(parsed: &ParsedBatch, dialect: Dialect) -> Option<Vec<&Expression>> {
    if !parsed.gaps.is_empty() {
        return None;
    }
    let mut generators: Vec<&Expression> = Vec::new();
    for node in parsed.statements.iter().flat_map(ExpressionWalk::dfs) {
        let Expression::Select(select) = node else {
            continue;
        };
        let from = select.from.iter().flat_map(|from| &from.expressions);
        for item in from.chain(select.joins.iter().map(|join| &join.this)) {
            if generates(item, dialect) {
                generators.push(item);
            }
        }
    }
    Some(generators)
}
