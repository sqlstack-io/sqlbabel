//! `divide_types`: the types a divide or a remainder of exact numbers works with.

use crate::operations::models::{DivideResult, NumberType, Operation};

/// The divisor's type, and the one the operation answers in when it has one.
pub(crate) fn divide_types(operation: Operation) -> Option<(NumberType, Option<NumberType>)> {
    match operation {
        Operation::ExactDivide {
            divisor,
            result: DivideResult::Fixed(result),
            ..
        } => Some((
            NumberType::Decimal(divisor),
            Some(NumberType::Decimal(result)),
        )),
        Operation::ExactDivide { divisor, .. } => Some((NumberType::Decimal(divisor), None)),
        Operation::WholeDivide {
            divisor, result, ..
        }
        | Operation::Remainder {
            divisor, result, ..
        } => Some((divisor, Some(result))),
        _ => None,
    }
}
