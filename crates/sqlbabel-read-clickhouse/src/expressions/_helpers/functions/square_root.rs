//! `sqrt`.

use sqlbabel_tree::operations::models::{BelowZero, FloatWidth, Operation};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::models::Kind;

/// `sqrt` answers in 64-bit floating point, and gives NaN below zero.
pub(crate) fn square_root((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let node = Node::Operation {
        operation: Operation::SquareRoot(BelowZero::Nan),
        operands: vec![to_float(value, kind, FloatWidth::Double)?],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}
