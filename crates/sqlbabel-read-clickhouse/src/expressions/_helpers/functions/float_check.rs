//! `isNaN`, `isInfinite`, `isFinite`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{CheckedNull, FloatIs, FloatWidth, Operation, WholeType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// Each of the functions, and what it looks for.
const FUNCTIONS: [(&str, FloatIs); 3] = [
    ("isNaN", FloatIs::Nan),
    ("isInfinite", FloatIs::Infinite),
    ("isFinite", FloatIs::Finite),
];
/// The type of the answer.
const DIGIT: WholeType = WholeType {
    bits: 8,
    signed: false,
};
/// The most bits of a whole number these functions take.
const MOST_BITS: u16 = 64;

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

/// An exact number becomes a 64-bit one first. The answer is a number, 1 or 0. A decimal and a whole number of more than 64 bits are not taken.
pub(crate) fn float_check(
    is: FloatIs,
    (value, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let is_taken = match kind {
        Kind::Float(_) => true,
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => whole.bits <= MOST_BITS,
        Kind::Decimal(_) | Kind::DoubleList | Kind::Other => false,
    };
    if !is_taken {
        return Err(Unread::UnsupportedTypes);
    }
    let (value, width) = match kind {
        Kind::Float(width) => (value, width),
        _ => (
            to_float(value, kind, FloatWidth::Double)?,
            FloatWidth::Double,
        ),
    };
    let check = Node::Operation {
        operation: Operation::FloatCheck {
            width,
            is,
            null: CheckedNull::Null,
        },
        operands: vec![value],
    };
    let node = Node::Operation {
        operation: Operation::TruthAsNumber(DIGIT),
        operands: vec![check],
    };
    Ok((node, Kind::Whole(DIGIT)))
}
