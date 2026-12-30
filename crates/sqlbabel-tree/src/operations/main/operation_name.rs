//! `operation_name`: what a refusal calls an operation.

use crate::operations::models::{Operation, Operator};

/// The name of `operation` in a refusal.
pub fn operation_name(operation: Operation) -> &'static str {
    match operation {
        Operation::ExactDivide { .. } => "exact divide",
        Operation::Arithmetic { operator, .. } => match operator {
            Operator::Add => "add",
            Operator::Subtract => "subtract",
            Operator::Multiply => "multiply",
        },
        Operation::Negate(_) => "negate",
        Operation::WholeArithmetic { operator, .. } => match operator {
            Operator::Add => "add whole numbers",
            Operator::Subtract => "subtract whole numbers",
            Operator::Multiply => "multiply whole numbers",
        },
        Operation::WholeNegate { .. } => "negate a whole number",
        Operation::WholeToDecimal { .. } => "whole number as a decimal",
        Operation::MayHideDivideByZero(_) => "divide by zero that may go unnoticed",
    }
}
