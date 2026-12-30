//! `needs_parentheses`: which nodes are safe beside an operator only in parentheses.

use crate::tree::models::{Node, Value};

/// Whether an operator beside `node` could split it or, before a minus sign, start a comment.
pub fn needs_parentheses(node: &Node) -> bool {
    match node {
        Node::Operation { .. } => true,
        Node::Value(Value::Integer(number)) => *number < 0,
        Node::Value(Value::Decimal(number)) => number.unscaled < 0,
        Node::Value(Value::Double(number)) => f64::from_bits(number.bits).is_sign_negative(),
        Node::Value(_) | Node::Column(_) => false,
    }
}
