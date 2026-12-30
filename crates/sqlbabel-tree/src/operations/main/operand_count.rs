//! `operand_count`: how many operands an operation takes.

use crate::operations::models::Operation;

/// How many operands `operation` takes.
pub fn operand_count(operation: Operation) -> usize {
    match operation {
        Operation::ExactDivide { .. } | Operation::Arithmetic { .. } => 2,
        Operation::Negate(_) => 1,
    }
}
