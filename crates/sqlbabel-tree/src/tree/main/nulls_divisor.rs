//! `nulls_divisor`: whether an operation is a whole-number divide or a remainder that turns a zero divisor into NULL.

use crate::operations::models::{OnZero, Operation};

/// Whether it is. Its other side can then fail beside a NULL that the written SQL itself makes, and a warehouse that sees the NULL first does not notice.
pub fn nulls_divisor(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::WholeDivide {
            on_zero: OnZero::Null,
            ..
        } | Operation::Remainder {
            on_zero: OnZero::Null,
            ..
        }
    )
}
