//! `can_overflow`: whether working out an exact number can fail because its type does not hold the answer.

use crate::operations::main::exact::exact_whole::exact_whole;
use crate::operations::main::exact::holds_whole::holds_whole;
use crate::operations::main::exact::passed_ends::passed_ends;
use crate::operations::main::exact::passes_digits::passes_digits;
use crate::operations::main::exact::quotient_can_pass::quotient_can_pass;
use crate::operations::models::{NumberType, Operation, PastRounding, PastType, Steps};
use crate::tree::models::Node;

/// Whether `node`, or anything inside it, is such a step. An add, a subtract or a multiply whose type holds every answer is not.
pub fn can_overflow(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let itself = match *operation {
        Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            past: PastType::Error,
        } => exact_whole(operator, left, right).is_none_or(|exact| !holds_whole(result, exact)),
        Operation::ToWhole {
            value,
            result,
            past: PastType::Error,
            ..
        } => passed_ends(value, result) != [false, false],
        Operation::Arithmetic {
            steps: Steps::Exact | Steps::HeldIn128 | Steps::Signed128,
            ..
        }
        | Operation::Round {
            past: PastRounding::Error,
            ..
        } => passes_digits(*operation),
        Operation::WholeDivide {
            dividend,
            divisor,
            result: result @ NumberType::Decimal(_),
            ..
        } => quotient_can_pass(dividend, divisor, result),
        Operation::WholeNegate {
            past: PastType::Error,
            ..
        }
        | Operation::Common {
            past: PastType::Error,
            ..
        }
        | Operation::WholeRound {
            past: PastRounding::Error,
            ..
        }
        | Operation::WholeAbsolute { .. }
        | Operation::FloatToDecimal { .. }
        | Operation::WholeDivide {
            result: NumberType::Whole(_),
            ..
        }
        | Operation::WholeWithin(_)
        | Operation::DecimalWithin { .. } => true,
        _ => false,
    };
    itself || operands.iter().any(can_overflow)
}
