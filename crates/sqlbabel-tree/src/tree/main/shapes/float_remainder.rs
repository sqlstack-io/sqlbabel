//! `float_remainder`: a remainder of two floating-point numbers, as a reader gives it.

use crate::operations::models::{FloatDivisor, FloatOnZero, FloatRemainderRule, Operation};
use crate::tree::main::failures::can_fail_unnoticed::can_fail_unnoticed;
use crate::tree::main::numbers::power_of_two::power_of_two;
use crate::tree::models::{Node, Unread};

/// The remainder of `left` and `right` by this rule. An exact one also says when the divisor is a written power of two. Not read when a side can fail itself: whether that goes unnoticed was not measured.
pub fn float_remainder(
    rule: FloatRemainderRule,
    on_zero: FloatOnZero,
    left: Node,
    right: Node,
) -> Result<Node, Unread> {
    if can_fail_unnoticed(&left) || can_fail_unnoticed(&right) {
        return Err(Unread::Unsupported);
    }
    let rule = if let FloatRemainderRule::Exact(width, _) = rule {
        FloatRemainderRule::Exact(
            width,
            power_of_two(&right).map_or(FloatDivisor::Any, FloatDivisor::PowerOfTwo),
        )
    } else {
        rule
    };
    Ok(Node::Operation {
        operation: Operation::FloatRemainder { rule, on_zero },
        operands: vec![left, right],
    })
}
