//! `overflows_beside_zero`: whether an operation's left side can be too large for its type beside a divisor that becomes NULL.

use crate::operations::models::Operation;
use crate::tree::main::failures::answers_on_zero::answers_on_zero;
use crate::tree::main::failures::can_overflow::can_overflow;
use crate::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use crate::tree::models::Node;

/// Whether `operation` divides `left` by `right` so. Some warehouses then answer NULL without noticing. A written number other than zero never becomes NULL.
pub fn overflows_beside_zero(operation: Operation, left: &Node, right: &Node) -> bool {
    answers_on_zero(operation) && can_overflow(left) && !is_nonzero_number(right)
}
