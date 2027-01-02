//! `sqrt` and `|/`.

use sqlbabel_tree::operations::models::{BelowZero, FloatWidth, Operation, RootDigits};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::models::Kind;

/// `sqrt` fails below zero. That of a numeric is one too. Its digits depend on the decimals the value is stored with, which are those of its type only in a column, and in an add, a subtract or a multiply of them. No calculation around it is read.
pub(crate) fn square_root((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let Kind::Decimal(decimal) = kind else {
        return root_sign((value, kind));
    };
    if !has_own_decimals(&value) {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::DecimalRoot {
            value: decimal,
            digits: RootDigits::ByValue,
            below_zero: BelowZero::Error,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Other))
}

/// Whether PostgreSQL stores `node` with the decimals of its type.
fn has_own_decimals(node: &Node) -> bool {
    match node {
        Node::Column(_) => true,
        Node::Operation {
            operation: Operation::Arithmetic { .. } | Operation::WholeToDecimal { .. },
            operands,
        } => operands.iter().all(has_own_decimals),
        _ => false,
    }
}

/// `|/` turns any number into 64-bit floating point first, a numeric too.
pub(crate) fn root_sign((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let node = Node::Operation {
        operation: Operation::SquareRoot(BelowZero::Error),
        operands: vec![to_float(value, kind, FloatWidth::Double)?],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}
