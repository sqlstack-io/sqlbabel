//! `sqrt`.

use sqlbabel_tree::operations::models::{BelowZero, FloatWidth, Operation};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::models::Kind;

/// `SQRT` fails below zero, and `SAFE.SQRT` gives NULL. That of a NUMERIC or a BIGNUMERIC is one too, which is not read yet.
pub(crate) fn square_root(
    (value, kind): (Node, Kind),
    below_zero: BelowZero,
) -> Result<(Node, Kind), Unread> {
    if matches!(kind, Kind::Decimal(_)) {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::SquareRoot(below_zero),
        operands: vec![to_float(value, kind, FloatWidth::Double)?],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}
