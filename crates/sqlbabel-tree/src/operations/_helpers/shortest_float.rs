//! `shortest_float`: a floating-point divide whose divisor is never zero.

use crate::operations::models::{FloatOnZero, Operation};
use crate::writing::models::Piece;

/// The shortest way to write the divide once its divisor is never zero, when every rule for zero means the same.
pub(crate) fn shortest_float(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<Vec<Piece>> {
    let Operation::FloatDivide { width, past, .. } = operation else {
        return None;
    };
    [
        FloatOnZero::InfinityOrNan,
        FloatOnZero::Error,
        FloatOnZero::ErrorUnlessNan,
    ]
    .into_iter()
    .filter_map(|on_zero| {
        recipe(Operation::FloatDivide {
            width,
            on_zero,
            past,
        })
    })
    .min_by_key(Vec::len)
}
