//! The bound on how deep a parsed tree may nest.

use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::parse::constants::{MAX_TREE_DEPTH, TOO_DEEP_MESSAGE, TREE_DROP_FRAME};
use crate::parse::errors::ParseError;

/// `statement`, or the depth refusal at `start` when its tree nests past the bound.
pub(crate) fn within_tree_depth(
    statement: Expression,
    start: usize,
) -> Result<Expression, ParseError> {
    let depth: usize = statement.tree_depth();
    match depth > MAX_TREE_DEPTH {
        false => Ok(statement),
        true => {
            stacker::grow(depth.saturating_mul(TREE_DROP_FRAME), move || {
                drop(statement)
            });
            Err(ParseError {
                message: TOO_DEEP_MESSAGE.to_owned(),
                position: start,
                syntax: false,
                guard: true,
            })
        }
    }
}
