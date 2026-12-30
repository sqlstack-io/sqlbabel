//! `operation_name`: what a refusal calls an operation.

use crate::operations::models::Operation;

/// The name of `operation` in a refusal.
pub fn operation_name(operation: Operation) -> &'static str {
    match operation {
        Operation::ExactDivide { .. } => "exact divide",
    }
}
