//! The size of a number without its sign, and its sign.

use sqlbabel_tree::operations::models::{
    NanSign, NumberType, Operation, SignOf, SignType, WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::operators::arithmetic::past_of_sign;
use crate::expressions::models::Kind;

/// The type of its sign.
const TINY: WholeType = WholeType {
    bits: 8,
    signed: true,
};

/// `abs` gives the unsigned type of the same size for a whole number, which holds every answer. A decimal keeps its type.
pub(crate) fn absolute((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let (operation, result) = match kind {
        Kind::Decimal(decimal) => (
            Operation::Absolute {
                value: decimal,
                result: decimal,
                past: past_of_sign(&value, decimal),
            },
            kind,
        ),
        Kind::Whole(value) => {
            let result = WholeType {
                bits: value.bits,
                signed: false,
            };
            (
                Operation::WholeAbsolute { value, result },
                Kind::Whole(result),
            )
        }
        Kind::Float(width) => (Operation::FloatAbsolute(width), kind),
        _ => return Err(Unread::UnsupportedTypes),
    };
    Ok((on(operation, value), result))
}

/// `sign` gives an Int8 for everything, and 1 for NaN.
pub(crate) fn sign((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let value_of = match kind {
        Kind::Decimal(value) => SignOf::Exact(NumberType::Decimal(value)),
        Kind::Whole(value) => SignOf::Exact(NumberType::Whole(value)),
        Kind::Float(width) => SignOf::Float {
            width,
            nan: NanSign::One,
        },
        _ => return Err(Unread::UnsupportedTypes),
    };
    let operation = Operation::Sign {
        value: value_of,
        result: SignType::Exact(NumberType::Whole(TINY)),
    };
    Ok((on(operation, value), Kind::Whole(TINY)))
}

fn on(operation: Operation, value: Node) -> Node {
    Node::Operation {
        operation,
        operands: vec![value],
    }
}
