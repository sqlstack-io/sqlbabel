//! `operator_sql`: the sign between two operands, which every warehouse spells the same.

use crate::operations::models::Operator;

/// The operator, with a space on each side.
pub fn operator_sql(operator: Operator) -> &'static str {
    match operator {
        Operator::Add => " + ",
        Operator::Subtract => " - ",
        Operator::Multiply => " * ",
    }
}
