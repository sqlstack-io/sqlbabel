//! `is_nonzero_number`: whether a node is a number written in the query, other than zero.

use std::num::FpCategory;

use crate::operations::models::Operation;
use crate::tree::models::{Node, Value};

/// Whether `node` is such a number, on its own or turned into another type. One that is worked out, such as `2 - 2`, is not.
pub fn is_nonzero_number(node: &Node) -> bool {
    match node {
        Node::Value(Value::Integer(number)) => *number != 0,
        Node::Value(Value::Decimal(number)) => number.unscaled != 0,
        Node::Value(Value::Double(number)) => {
            f64::from_bits(number.bits).classify() != FpCategory::Zero
        }
        Node::Operation {
            operation:
                Operation::WholeToDecimal { .. }
                | Operation::ToDecimal { .. }
                | Operation::ToFloat { .. },
            operands,
        } => operands.iter().all(is_nonzero_number),
        _ => false,
    }
}
