//! `left_out`: a side that changes nothing, which Databricks leaves out before it works a step out.

use crate::operations::models::Operator;
use crate::tree::models::{Node, Value};

/// Whether `side` is, or may be worked out as, the number that changes nothing.
pub(crate) fn may_be_left_out(operator: Operator, side: &Node) -> bool {
    match (operator, side) {
        (Operator::Subtract, _) => false,
        (Operator::Add, Node::Value(value)) => *value == Value::Integer(0),
        (Operator::Multiply, Node::Value(value)) => *value == Value::Integer(1),
        (_, side) => !has_column(side),
    }
}

fn has_column(node: &Node) -> bool {
    match node {
        Node::Operation { operands, .. } => operands.iter().any(has_column),
        Node::Value(_) => false,
        _ => true,
    }
}
