//! `nulls_divisor`: whether an operation divides one number by another and turns a zero divisor into NULL.

use crate::operations::models::{FloatOnZero, OnZero, Operation};

/// Whether it is. A side of it can then fail beside a NULL that the written SQL itself makes, and a warehouse whose types hold more does not notice.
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
        } | Operation::FloatDivide {
            on_zero: FloatOnZero::Null,
            ..
        } | Operation::FloatRemainder {
            on_zero: FloatOnZero::Null,
            ..
        }
    )
}
