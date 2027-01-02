//! `marked_beside_null`: a step of a function that does not fail on zero, marked where a failure beside NULL can go unnoticed.

use crate::operations::models::{FloatOnZero, Hides, OnZero, Operation};
use crate::tree::main::failures::can_fail_unnoticed::can_fail_unnoticed;
use crate::tree::main::failures::can_overflow::can_overflow;
use crate::tree::main::numbers::is_written_number::is_written_number;
use crate::tree::models::Node;

/// `node` with that mark in place of any other. The function turns no failure inside it into NULL or zero, but may not notice one beside a side that is NULL. A dividend that fails is always noticed where a NULL divisor gives zero, and so is the base of a power. A number written in the query is never NULL.
pub fn marked_beside_null(node: Node) -> Node {
    let step = match node {
        Node::Operation {
            operation: Operation::MayHideFailure(_),
            mut operands,
        } if operands.len() == 1 => operands.remove(0),
        other => other,
    };
    let fails = |side: &Node| can_fail_unnoticed(side) || can_overflow(side);
    let is_hidden = match &step {
        Node::Operation {
            operation,
            operands,
        } => {
            let shows_first = matches!(
                operation,
                Operation::Power(_)
                    | Operation::ExactDivide {
                        on_zero: OnZero::ZeroEvenIfDivisorNull,
                        ..
                    }
                    | Operation::FloatDivide {
                        on_zero: FloatOnZero::ZeroEvenIfDivisorNull,
                        ..
                    }
            );
            matches!(operands.as_slice(), [left, right]
                if (!shows_first && fails(left) && !is_written_number(right))
                    || (fails(right) && !is_written_number(left)))
        }
        _ => false,
    };
    if !is_hidden {
        return step;
    }
    Node::Operation {
        operation: Operation::MayHideFailure(Hides::BesideNullNotZero),
        operands: vec![step],
    }
}
