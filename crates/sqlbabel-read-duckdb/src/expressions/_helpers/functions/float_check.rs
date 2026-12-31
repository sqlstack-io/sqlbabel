//! `isnan`, `isinf`, `isfinite`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{CheckedNull, FloatIs, FloatWidth, Operation};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// Each of the functions, and what it looks for.
const FUNCTIONS: [(&str, FloatIs); 3] = [
    ("isnan", FloatIs::Nan),
    ("isinf", FloatIs::Infinite),
    ("isfinite", FloatIs::Finite),
];

/// What `expression` looks for and in what, when it is one of these functions.
pub(crate) fn asked(expression: &Expression) -> Option<(FloatIs, &Expression)> {
    let Expression::Function(call) = expression else {
        return None;
    };
    let [value] = call.args.as_slice() else {
        return None;
    };
    FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .map(|(_, is)| (is, value))
}

/// An exact number becomes a 64-bit one first. The answer is true or false, which no operation takes yet.
pub(crate) fn float_check(
    is: FloatIs,
    (value, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = match kind {
        Kind::Float(width) => width,
        _ => FloatWidth::Double,
    };
    let check = Node::Operation {
        operation: Operation::FloatCheck {
            width,
            is,
            null: CheckedNull::Null,
        },
        operands: vec![to_float(value, kind, width)?],
    };
    Ok((check, Kind::Other))
}
