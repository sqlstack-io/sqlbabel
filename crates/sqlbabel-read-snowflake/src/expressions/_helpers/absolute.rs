//! The size of a number without its sign, and its sign.

use sqlbabel_tree::operations::models::{
    DecimalType, FloatWidth, NanSign, NumberType, Operation, PastType, SignOf, SignType,
};
use sqlbabel_tree::tree::models::{ColumnType as Kind, Node, Unread};

/// The most digits a number holds.
const MAX_PRECISION: u8 = 38;
/// The digits before the point the answer's type has at least.
const LEAST_WHOLE: u8 = 2;
/// The type of a number's sign.
const SIGN: DecimalType = DecimalType {
    precision: 2,
    scale: 0,
};

/// `ABS` keeps the decimals, and has at least two digits before the point where 38 digits allow them.
pub(crate) fn absolute((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let (operation, result) = match kind {
        Kind::Decimal(value) => {
            let least = value.scale.saturating_add(LEAST_WHOLE).min(MAX_PRECISION);
            let result = DecimalType {
                precision: value.precision.max(least),
                scale: value.scale,
            };
            (
                Operation::Absolute {
                    value,
                    result,
                    past: PastType::Error,
                },
                Kind::Decimal(result),
            )
        }
        Kind::Float(width) => (Operation::FloatAbsolute(width), kind),
        _ => return Err(Unread::UnsupportedTypes),
    };
    Ok((on(operation, value), result))
}

/// `SIGN` of a floating-point number is one too, and 0 for NaN and for -0.
pub(crate) fn sign((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let (value_of, result, result_kind) = match kind {
        Kind::Decimal(value) => (
            SignOf::Exact(NumberType::Decimal(value)),
            SignType::Exact(NumberType::Decimal(SIGN)),
            Kind::Decimal(SIGN),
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
