//! The size of a number without its sign, and its sign.

use sqlbabel_tree::operations::models::{
    DecimalType, FloatWidth, NanSign, NumberType, Operation, PastType, SignOf, SignType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// A numeric's sign, which has no decimals.
const DIGIT: DecimalType = DecimalType {
    precision: 1,
    scale: 0,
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

/// `sign` gives a 64-bit number for anything but a numeric, and 0 for NaN and for -0.
pub(crate) fn sign((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let (value_of, result, result_kind) = match kind {
        Kind::Decimal(value) => (
            SignOf::Exact(NumberType::Decimal(value)),
            SignType::Exact(NumberType::Decimal(DIGIT)),
            Kind::Decimal(DIGIT),
        ),
        Kind::Whole(value) => (
            SignOf::Exact(NumberType::Whole(value)),
            SignType::Double,
            Kind::Float(FloatWidth::Double),
        ),
        Kind::Float(width) => (
            SignOf::Float {
                width,
                nan: NanSign::Zero,
            },
            SignType::Double,
            Kind::Float(FloatWidth::Double),
        ),
        _ => return Err(Unread::UnsupportedTypes),
    };
    let operation = Operation::Sign {
        value: value_of,
        result,
    };
    Ok((on(operation, value), result_kind))
}

fn on(operation: Operation, value: Node) -> Node {
    Node::Operation {
        operation,
        operands: vec![value],
    }
}
