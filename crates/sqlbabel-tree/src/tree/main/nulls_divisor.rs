//! `nulls_divisor`: whether an operation divides one exact number by another and turns a zero divisor into NULL.

use crate::operations::models::{OnZero, Operation};

/// Whether it is. A side of it can then fail beside a NULL that the written SQL itself makes, and a warehouse whose types hold more does not notice. Floating point never fails so.
pub fn nulls_divisor(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::ExactDivide {
            on_zero: OnZero::Null,
            ..
        } | Operation::WholeDivide {
            on_zero: OnZero::Null,
            ..
        } | Operation::Remainder {
            on_zero: OnZero::Null,
            ..
        }
    )
}
