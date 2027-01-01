//! `overflows_beside_zero`: whether an operation's left side can be too large for its type beside a divisor that becomes NULL.

use crate::operations::models::{NumberType, OnZero, Operation};
use crate::tree::main::can_overflow::can_overflow;
use crate::tree::main::is_nonzero_number::is_nonzero_number;
use crate::tree::models::Node;

/// Whether `operation` divides the whole number `left` by the whole number `right` so. Some warehouses then answer NULL without noticing. A written number other than zero never becomes NULL.
pub fn overflows_beside_zero(operation: Operation, left: &Node, right: &Node) -> bool {
    let is_whole = matches!(
        operation,
        Operation::WholeDivide {
            dividend: NumberType::Whole(_),
            divisor: NumberType::Whole(_),
            on_zero: OnZero::Null,
            ..
        } | Operation::Remainder {
            dividend: NumberType::Whole(_),
            divisor: NumberType::Whole(_),
            on_zero: OnZero::Null,
            ..
        }
    );
    is_whole && can_overflow(left) && !is_nonzero_number(right)
}
