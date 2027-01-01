//! The size of a number without its sign, and its sign.

use sqlbabel_tree::operations::models::{
    DecimalType, FloatWidth, NumberType, Operation, PastType, SignOf, SignType, ZeroSign,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::operators::arithmetic::BIGNUMERIC;
use crate::expressions::_helpers::operators::divide::{NUMERIC, is_numeric};
use crate::expressions::_helpers::operators::safe::safe_negate;
use crate::expressions::models::Kind;

/// `ABS` keeps the type, and fails on the smallest whole number.
pub(crate) fn absolute((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let (operation, result) = match kind {
        Kind::Decimal(value) => {
            let result = own_type(value);
            (
                Operation::Absolute {
                    value,
                    result,
                    past: PastType::Error,
                },
                Kind::Decimal(result),
            )
        }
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

/// `SAFE.ABS`. Only the lowest whole number and the lowest BIGNUMERIC fail. The other sign of a whole number has the same size, and is NULL for the lowest one. The BIGNUMERIC is not read.
pub(crate) fn safe_absolute((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    match kind {
        Kind::Whole(_) => absolute(safe_negate((value, kind))?),
        Kind::Decimal(decimal) if !is_numeric(decimal) => Err(Unread::Unsupported),
        _ => absolute((value, kind)),
    }
}

/// `SIGN` keeps the type and NaN, and gives 0 for -0.
pub(crate) fn sign((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let (operation, result) = match kind {
        Kind::Decimal(value) => {
            let result = own_type(value);
            (
                Operation::Sign {
                    value: SignOf::Exact(NumberType::Decimal(value)),
                    result: SignType::Exact(NumberType::Decimal(result)),
                },
                Kind::Decimal(result),
            )
        }
        Kind::Whole(value) => (
            Operation::Sign {
                value: SignOf::Exact(NumberType::Whole(value)),
                result: SignType::Exact(NumberType::Whole(value)),
            },
            kind,
        ),
        Kind::Float(width) => (
            Operation::FloatSign {
                width,
                zero: ZeroSign::Dropped,
            },
            Kind::Float(FloatWidth::Double),
        ),
        _ => return Err(Unread::UnsupportedTypes),
    };
    Ok((on(operation, value), result))
}

fn on(operation: Operation, value: Node) -> Node {
    Node::Operation {
        operation,
        operands: vec![value],
    }
}

/// The type BigQuery keeps a decimal in.
fn own_type(value: DecimalType) -> DecimalType {
    if is_numeric(value) {
        NUMERIC
    } else {
        BIGNUMERIC
    }
}
