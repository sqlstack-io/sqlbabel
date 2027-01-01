//! `overflows_after_null`: whether the divisor of two decimals can be too large for its type after a dividend that is NULL.

use crate::operations::models::{NumberType, Operation};
use crate::tree::main::can_overflow::can_overflow;
use crate::tree::main::is_written_number::is_written_number;
use crate::tree::main::nulls_divisor::nulls_divisor;
use crate::tree::models::Node;

/// Whether `operation` divides `left` by `right` so, and turns a zero divisor into NULL. Some warehouses then answer NULL without noticing. A number written in the query is never NULL. What two whole numbers do there has no mark.
pub fn overflows_after_null(operation: Operation, left: &Node, right: &Node) -> bool {
    let is_whole = matches!(
        operation,
        Operation::WholeDivide {
            dividend: NumberType::Whole(_),
            divisor: NumberType::Whole(_),
            ..
        } | Operation::Remainder {
            dividend: NumberType::Whole(_),
            divisor: NumberType::Whole(_),
            ..
        }
    );
    nulls_divisor(operation) && !is_whole && can_overflow(right) && !is_written_number(left)
}
