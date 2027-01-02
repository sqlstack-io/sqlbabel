//! `changed_by_zero_sign`: whether the sign BigQuery gives a zero can change another number.

use crate::tree::_helpers::zero_signs::{shows_zero_sign, zero_signs};
use crate::tree::models::Node;

/// Whether an operation in `node` gives an infinity for a zero that can have either sign on BigQuery, such as the 0 or -0 that `ROUND(a)` gives in `IEEE_DIVIDE(1, ROUND(a))`.
#[must_use]
pub fn changed_by_zero_sign(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    operands.iter().enumerate().any(|(position, side)| {
        let signs = zero_signs(side);
        (signs.plus && signs.minus && shows_zero_sign(*operation, operands, position))
            || changed_by_zero_sign(side)
    })
}
