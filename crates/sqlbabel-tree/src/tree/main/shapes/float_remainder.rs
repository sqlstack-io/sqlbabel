//! `float_remainder`: a remainder of two 64-bit floating-point numbers, as a reader gives it.

use crate::operations::models::{
    FloatDivisor, FloatOnZero, FloatRemainderRule, Operation, PastFloat,
};
use crate::tree::main::failures::can_fail_unnoticed::can_fail_unnoticed;
use crate::tree::main::numbers::power_of_two::power_of_two;
use crate::tree::models::{Node, Unread};

/// `left` and `right` as an exact remainder, or as a divided one whose steps give infinity or zero past the limits. Not read when a side can fail itself: whether that goes unnoticed was not measured.
pub fn float_remainder(
    is_exact: bool,
    on_zero: FloatOnZero,
    left: Node,
    right: Node,
) -> Result<Node, Unread> {
    if can_fail_unnoticed(&left) || can_fail_unnoticed(&right) {
        return Err(Unread::Unsupported);
    }
    let rule = if is_exact {
        FloatRemainderRule::Exact(
            power_of_two(&right).map_or(FloatDivisor::Any, FloatDivisor::PowerOfTwo),
        )
    } else {
        FloatRemainderRule::Divided(PastFloat::InfinityOrZero)
    };
    Ok(Node::Operation {
        operation: Operation::FloatRemainder { rule, on_zero },
        operands: vec![left, right],
    })
}
