//! `sqrt`.

use sqlbabel_tree::operations::models::{
    BelowZero, DecimalType, FloatWidth, Operation, RootDigits,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::operators::divide::is_numeric;
use crate::expressions::models::Kind;

/// The most digits before the point with which BigQuery always rounds the exact root.
const SURE_WHOLE: u8 = 8;

/// `SQRT` fails below zero, and `SAFE.SQRT` gives NULL. That of a NUMERIC is a decimal. That of a BIGNUMERIC is one too, which is not read.
pub(crate) fn square_root(
    (value, kind): (Node, Kind),
    below_zero: BelowZero,
) -> Result<(Node, Kind), Unread> {
    if let Kind::Decimal(decimal) = kind {
        return decimal_root(value, decimal, below_zero);
    }
    let node = Node::Operation {
        operation: Operation::SquareRoot(below_zero),
        operands: vec![to_float(value, kind, FloatWidth::Double)?],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}

/// No calculation around this one is read, as few other warehouses have its digits.
fn decimal_root(
    node: Node,
    value: DecimalType,
    below_zero: BelowZero,
) -> Result<(Node, Kind), Unread> {
    if !is_numeric(value) {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::DecimalRoot {
            value,
            digits: if value.precision.saturating_sub(value.scale) <= SURE_WHOLE {
                RootDigits::Nine
            } else {
                RootDigits::NineInBinary
            },
            below_zero,
        },
        operands: vec![node],
    };
    Ok((node, Kind::Other))
}
