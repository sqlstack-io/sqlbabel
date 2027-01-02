//! `quotient_can_pass`: whether a quotient cut to a whole number can be outside the answer's type.

use crate::operations::main::exact::digits_of_whole::digits_of_whole;
use crate::operations::main::exact::exact_decimal::exact_decimal;
use crate::operations::main::exact::exact_quotient::exact_quotient;
use crate::operations::main::exact::holds_whole::holds_whole;
use crate::operations::models::NumberType;

/// Whether a quotient cut to a whole number can be outside `result`. Between whole numbers only the smallest one over -1 can be larger than the dividend, or a negative one where the answer has no sign.
pub fn quotient_can_pass(dividend: NumberType, divisor: NumberType, result: NumberType) -> bool {
    if let (NumberType::Whole(left), NumberType::Whole(right), NumberType::Whole(result)) =
        (dividend, divisor, result)
    {
        let grows = left.signed && right.signed && result.bits <= left.bits;
        return grows || !holds_whole(result, left) || (right.signed && !result.signed);
    }
    let digits = || exact_quotient(exact_decimal(dividend)?, exact_decimal(divisor)?);
    let held = match result {
        NumberType::Decimal(kind) => kind.precision.checked_sub(kind.scale),
        NumberType::Whole(kind) => digits_of_whole(kind).and_then(|most| most.checked_sub(1)),
    };
    match (digits(), held) {
        (Some(every), Some(held)) => every.precision > held,
        _ => true,
    }
}
