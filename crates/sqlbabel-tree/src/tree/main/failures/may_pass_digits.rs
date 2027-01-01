//! `may_pass_digits`: whether a decimal can have more digits than a warehouse's type says.

use crate::operations::main::exact::digits_of_whole::digits_of_whole;
use crate::operations::main::exact::exact_result::exact_result;
use crate::operations::main::exact::exact_rounded::exact_rounded;
use crate::operations::models::{DecimalType, DivideResult, Operation};
use crate::tree::models::Node;

/// Whether some values give `node` more than `most` digits, before any type cuts it down. A column and a constant never do.
pub fn may_pass_digits(node: &Node, most: u8) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let digits = match *operation {
        Operation::Arithmetic {
            operator,
            left,
            right,
            ..
        } => exact_result(operator, left, right).map(|exact| exact.precision),
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            ..
        } => quotient_digits(dividend, divisor, result),
        Operation::Round {
            value,
            digits,
            rounding,
            ..
        } => exact_rounded(value, digits, rounding).map(|exact| exact.precision),
        Operation::WholeToDecimal { value, result } => {
            digits_of_whole(value).and_then(|whole| whole.checked_add(result.scale))
        }
        Operation::Negate { .. }
        | Operation::Absolute { .. }
        | Operation::Sign { .. }
        | Operation::MayHideFailure(_) => Some(0),
        _ => None,
    };
    digits.is_none_or(|digits| digits > most)
        || operands.iter().any(|one| may_pass_digits(one, most))
}

/// The digits of the largest dividend over the smallest divisor.
fn quotient_digits(dividend: DecimalType, divisor: DecimalType, result: DecimalType) -> Option<u8> {
    dividend
        .precision
        .checked_sub(dividend.scale)?
        .checked_add(divisor.scale)?
        .checked_add(result.scale)
}
