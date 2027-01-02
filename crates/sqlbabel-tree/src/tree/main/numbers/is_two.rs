//! `is_two`: whether a node is the number 2 written in the query.

use crate::operations::models::Operation;
use crate::tree::constants::TWO;
use crate::tree::models::{Node, Value};

/// Whether `node` is written as 2, as 2.0 or with an exponent, on its own or turned into floating point.
pub fn is_two(node: &Node) -> bool {
    match node {
        Node::Value(Value::Integer(number)) => i128::from(*number) == TWO,
        Node::Value(Value::Decimal(number)) => {
            10_i128
                .checked_pow(number.scale.into())
                .and_then(|one| one.checked_mul(TWO))
                == Some(number.unscaled)
        }
        Node::Value(Value::Double(number)) => number.bits == 2.0_f64.to_bits(),
        Node::Operation {
            operation: Operation::ToFloat { .. },
            operands,
        } => operands.iter().all(is_two),
        _ => false,
    }
}
