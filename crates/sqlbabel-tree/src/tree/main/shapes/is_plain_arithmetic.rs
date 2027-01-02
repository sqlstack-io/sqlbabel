//! `is_plain_arithmetic`: whether a node only adds, subtracts, multiplies, divides, rounds and changes signs.

use crate::operations::models::Operation;
use crate::tree::main::failures::can_overflow::can_overflow;
use crate::tree::models::Node;

/// Whether it is, or is a column or a written number. Then it can fail only on a zero divisor or on a number too large, which are the failures measured inside the functions that do not fail on zero. A rounding or an absolute value that can be too large is not, as that was not measured.
pub fn is_plain_arithmetic(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return true;
    };
    let cannot_fail = matches!(
        operation,
        Operation::Round { .. }
            | Operation::WholeRound { .. }
            | Operation::FloatRound { .. }
            | Operation::FloatRoundDecimals { .. }
            | Operation::FloatRoundTens { .. }
            | Operation::Absolute { .. }
            | Operation::WholeAbsolute { .. }
            | Operation::FloatAbsolute(_)
    ) && !can_overflow(node);
    let was_measured = matches!(
        operation,
        Operation::Arithmetic { .. }
            | Operation::WholeArithmetic { .. }
            | Operation::FloatArithmetic { .. }
            | Operation::ExactDivide { .. }
            | Operation::FloatDivide { .. }
            | Operation::Negate { .. }
            | Operation::WholeNegate { .. }
            | Operation::FloatNegate(_)
            | Operation::WholeToDecimal { .. }
            | Operation::ToDecimal { .. }
            | Operation::ToFloat { .. }
            | Operation::MayHideFailure(_)
    );
    (cannot_fail || was_measured) && operands.iter().all(is_plain_arithmetic)
}
