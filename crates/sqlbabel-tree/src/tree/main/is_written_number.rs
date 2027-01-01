//! `is_written_number`: whether a node is a number written in the query.

use crate::operations::models::Operation;
use crate::tree::models::{Node, Value};

/// Whether `node` is such a number, on its own or turned into another type. One that is worked out, such as `2 - 2`, is not.
pub fn is_written_number(node: &Node) -> bool {
    match node {
        Node::Value(Value::Integer(_) | Value::Decimal(_) | Value::Double(_)) => true,
        Node::Operation {
            operation:
                Operation::WholeToDecimal { .. }
                | Operation::ToDecimal { .. }
                | Operation::ToFloat { .. },
            operands,
        } => operands.iter().all(is_written_number),
        _ => false,
    }
}
