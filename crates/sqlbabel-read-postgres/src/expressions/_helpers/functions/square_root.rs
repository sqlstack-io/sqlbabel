//! `sqrt` and `|/`.

use sqlbabel_tree::operations::models::{BelowZero, FloatWidth, Operation};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::models::Kind;

/// `sqrt` fails below zero. That of a numeric is one too, which is not read yet.
pub(crate) fn square_root((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    if matches!(kind, Kind::Decimal(_)) {
        return Err(Unread::UnsupportedTypes);
    }
    root_sign((value, kind))
}

/// `|/` turns any number into 64-bit floating point first, a numeric too.
pub(crate) fn root_sign((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let node = Node::Operation {
        operation: Operation::SquareRoot(BelowZero::Error),
        operands: vec![to_float(value, kind, FloatWidth::Double)?],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}
