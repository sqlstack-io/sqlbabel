//! `answers_on_zero`: whether an operation divides one number by another and gives NULL or zero for a zero divisor.

use crate::operations::models::{FloatOnZero, OnZero, Operation};

/// Whether it is. A side of it can then fail beside a zero or a NULL for which the written SQL has an answer of its own, and a warehouse that stops there, or whose types hold more, does not notice.
pub fn answers_on_zero(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::ExactDivide { on_zero, .. }
            | Operation::WholeDivide { on_zero, .. }
            | Operation::Remainder { on_zero, .. }
            if !matches!(on_zero, OnZero::Error | OnZero::ErrorEvenIfDividendNull)
    ) || matches!(
        operation,
        Operation::FloatDivide { on_zero, .. } | Operation::FloatRemainder { on_zero, .. }
            if matches!(
                on_zero,
                FloatOnZero::Null | FloatOnZero::Zero | FloatOnZero::ZeroEvenIfDivisorNull
            )
    )
}
