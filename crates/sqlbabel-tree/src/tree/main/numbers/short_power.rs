//! `short_power`: which short power a node is written as.

use crate::tree::models::{Node, Value};

/// The 2, 3 or 4 that `node` is, as a whole number.
pub fn short_power(node: &Node) -> Option<u8> {
    match node {
        Node::Value(Value::Integer(2)) => Some(2),
        Node::Value(Value::Integer(3)) => Some(3),
        Node::Value(Value::Integer(4)) => Some(4),
        _ => None,
    }
}
