//! `shortest_float`: a floating-point divide or remainder whose divisor is never zero.

use crate::operations::models::{FloatOnZero, Operation};
use crate::writing::models::Piece;

/// The shortest way to write it once its divisor is never zero, when every rule for zero means the same.
pub(crate) fn shortest_float(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<Vec<Piece>> {
    let with_rule = |on_zero: FloatOnZero| match operation {
        Operation::FloatDivide { width, past, .. } => Some(Operation::FloatDivide {
            width,
            on_zero,
            past,
        }),
        Operation::FloatRemainder { rule, .. } => Some(Operation::FloatRemainder { rule, on_zero }),
        _ => None,
    };
    [
        FloatOnZero::InfinityOrNan,
        FloatOnZero::Error,
        FloatOnZero::ErrorUnlessNan,
    ]
    .into_iter()
    .filter_map(|on_zero| recipe(with_rule(on_zero)?))
    .min_by_key(Vec::len)
}
