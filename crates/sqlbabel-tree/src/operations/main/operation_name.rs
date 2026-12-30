//! `operation_name`: what a refusal calls an operation.

use crate::operations::models::{Operation, Operator};

/// The name of `operation` in a refusal.
pub fn operation_name(operation: Operation) -> &'static str {
    match operation {
        Operation::ExactDivide { .. } => "exact divide",
        Operation::Arithmetic {
            operator: Operator::Add,
            ..
        } => "add",
        Operation::Arithmetic {
            operator: Operator::Subtract,
            ..
        } => "subtract",
        Operation::Arithmetic {
            operator: Operator::Multiply,
            ..
        } => "multiply",
        Operation::Negate(_) => "negate",
    }
}
