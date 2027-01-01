//! The size of a number without its sign, and its sign.

use sqlbabel_tree::operations::models::{
    NanSign, NumberType, Operation, PastType, SignOf, SignType, WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The type of its sign.
const TINY: WholeType = WholeType {
    bits: 8,
    signed: true,
};

/// `abs` keeps the type, and fails on the smallest whole number.
pub(crate) fn absolute((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let (operation, result) = match kind {
        Kind::Decimal(value) => (
            Operation::Absolute {
                value,
                result: value,
                past: PastType::Error,
            },
            kind,
        ),
        Kind::Whole(value) => (
            Operation::WholeAbsolute {
                value,
                result: value,
            },
            kind,
        ),
        Kind::Float(width) => (Operation::FloatAbsolute(width), kind),
        _ => return Err(Unread::UnsupportedTypes),
    };
    Ok((on(operation, value), result))
}

/// `sign` gives a TINYINT for everything, and 0 for NaN.
pub(crate) fn sign((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let value_of = match kind {
        Kind::Decimal(value) => SignOf::Exact(NumberType::Decimal(value)),
        Kind::Whole(value) => SignOf::Exact(NumberType::Whole(value)),
        Kind::Float(width) => SignOf::Float {
            width,
            nan: NanSign::Zero,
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
