//! `sqrt`.

use sqlbabel_tree::operations::models::{BelowZero, FloatWidth, Operation};
use sqlbabel_tree::tree::models::{ColumnType as Kind, Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;

/// `SQRT` answers in 64-bit floating point, and fails below zero.
pub(crate) fn square_root((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let node = Node::Operation {
        operation: Operation::SquareRoot(BelowZero::Error),
        operands: vec![to_float(value, kind, FloatWidth::Double)?],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}
