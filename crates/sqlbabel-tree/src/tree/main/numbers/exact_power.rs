//! `exact_power`: a decimal times itself, with every digit kept.

use crate::operations::main::exact::exact_result::exact_result;
use crate::operations::models::{DecimalType, Operation, Operator, Steps};
use crate::tree::models::Node;

/// `value` times itself, `exponent` times over, and the type that holds every answer. `None` when that type has too many digits to count.
pub fn exact_power(value: &Node, kind: DecimalType, exponent: u8) -> Option<(Node, DecimalType)> {
    let mut power = (value.clone(), kind);
    for _ in 1..exponent {
        let (product, left) = power;
        let result = exact_result(Operator::Multiply, left, kind)?;
        let node = Node::Operation {
            operation: Operation::Arithmetic {
                operator: Operator::Multiply,
                left,
                right: kind,
                result,
                steps: Steps::Exact,
            },
            operands: vec![product, value.clone()],
        };
        power = (node, result);
    }
    Some(power)
}
