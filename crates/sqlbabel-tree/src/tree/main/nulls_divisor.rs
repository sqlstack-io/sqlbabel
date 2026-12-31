//! `nulls_divisor`: whether an operation divides one whole number by another and turns a zero divisor into NULL.

use crate::operations::models::{NumberType, OnZero, Operation};

/// Whether it is. Its other side can then fail beside a NULL that the written SQL itself makes, and a warehouse that sees the NULL first does not notice. A decimal on either side is not one: what its overflow does there is not measured yet.
pub fn nulls_divisor(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::WholeDivide {
            dividend: NumberType::Whole(_),
            divisor: NumberType::Whole(_),
            on_zero: OnZero::Null,
            ..
        } | Operation::Remainder {
            dividend: NumberType::Whole(_),
            divisor: NumberType::Whole(_),
            on_zero: OnZero::Null,
            ..
        }
    )
}
