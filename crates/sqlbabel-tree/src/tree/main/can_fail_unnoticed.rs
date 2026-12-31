//! `can_fail_unnoticed`: whether working a node out can fail in a way that another side may hide.

use crate::operations::models::{BelowZero, FloatOnZero, OnZero, Operation};
use crate::tree::main::is_nonzero_number::is_nonzero_number;
use crate::tree::models::Node;

/// Whether `node`, or anything inside it, is a square root that fails below zero, or a divide that fails on zero and whose divisor is not a written number other than zero.
pub fn can_fail_unnoticed(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let fails_on_zero = matches!(
        operation,
        Operation::ExactDivide {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } | Operation::WholeDivide {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } | Operation::Remainder {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } | Operation::FloatDivide {
            on_zero: FloatOnZero::Error | FloatOnZero::ErrorUnlessNan,
            ..
        }
    );
    matches!(operation, Operation::SquareRoot(BelowZero::Error))
        || (fails_on_zero && !operands.get(1).is_some_and(is_nonzero_number))
        || operands.iter().any(can_fail_unnoticed)
}
