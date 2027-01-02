//! `are_measured_inside`: whether both sides of a function that does not fail on zero are ones it was measured on.

use crate::tree::main::shapes::is_plain_arithmetic::is_plain_arithmetic;
use crate::tree::models::Node;

/// Whether both only add, subtract, multiply, divide, round and change signs, or one `was_measured` and the other is a column or a written number. What the function does when a side fails in another way is not known.
pub fn are_measured_inside(
    left: &Node,
    right: &Node,
    was_measured: impl Fn(&Node) -> bool,
) -> bool {
    let is_single = |side: &Node| !matches!(side, Node::Operation { .. });
    (is_plain_arithmetic(left) && is_plain_arithmetic(right))
        || (was_measured(left) && is_single(right))
        || (is_single(left) && was_measured(right))
}
