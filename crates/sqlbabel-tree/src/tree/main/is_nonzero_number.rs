//! `is_nonzero_number`: whether a node is a number written in the query, other than zero.

use crate::tree::models::{Node, Value};

/// Whether `node` is such a number. One that is worked out, such as `2 - 2`, is not.
pub fn is_nonzero_number(node: &Node) -> bool {
    match node {
        Node::Value(Value::Integer(number)) => *number != 0,
        Node::Value(Value::Decimal(number)) => number.unscaled != 0,
        _ => false,
    }
}
