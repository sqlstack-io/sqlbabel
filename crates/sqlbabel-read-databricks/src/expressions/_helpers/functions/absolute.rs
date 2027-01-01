//! The size of a number without its sign, and its sign.

use sqlbabel_tree::operations::models::{
    FloatWidth, NumberType, Operation, PastType, SignOf, SignType, ZeroSign,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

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

/// `sign` and `signum` give a DOUBLE for everything, and keep NaN and the sign of zero.
pub(crate) fn sign((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let operation = match kind {
        Kind::Decimal(value) => Operation::Sign {
            value: SignOf::Exact(NumberType::Decimal(value)),
            result: SignType::Double,
        },
        Kind::Whole(value) => Operation::Sign {
            value: SignOf::Exact(NumberType::Whole(value)),
            result: SignType::Double,
        },
        Kind::Float(width) => Operation::FloatSign {
            width,
            zero: ZeroSign::Kept,
        },
        _ => return Err(Unread::UnsupportedTypes),
    };
    Ok((on(operation, value), Kind::Float(FloatWidth::Double)))
}

fn on(operation: Operation, value: Node) -> Node {
    Node::Operation {
        operation,
        operands: vec![value],
    }
}
