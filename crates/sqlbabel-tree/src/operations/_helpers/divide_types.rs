//! `divide_types`: the types a divide or a remainder of exact numbers works with.

use crate::operations::models::{DecimalType, DivideResult, NumberType, Operation};

/// The divisor's type, and the decimal the operation answers in when it has one.
pub(crate) fn divide_types(operation: Operation) -> Option<(NumberType, Option<DecimalType>)> {
    match operation {
        Operation::ExactDivide {
            divisor,
            result: DivideResult::Fixed(result),
            ..
        } => Some((NumberType::Decimal(divisor), Some(result))),
        Operation::ExactDivide { divisor, .. } => Some((NumberType::Decimal(divisor), None)),
        Operation::WholeDivide { divisor, .. } | Operation::Remainder { divisor, .. } => {
            Some((divisor, None))
        }
        _ => None,
    }
}
