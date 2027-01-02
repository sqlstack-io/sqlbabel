//! `L1Norm`, `L2Norm`, `L2SquaredNorm` and `LinfNorm`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{FloatWidth, LengthOf, ListNulls, Operation, PastFloat};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// Each function by its names, and what it measures.
const FUNCTIONS: [(&str, LengthOf); 8] = [
    ("L1Norm", LengthOf::Sizes),
    ("normL1", LengthOf::Sizes),
    ("L2Norm", LengthOf::Squares),
    ("normL2", LengthOf::Squares),
    ("L2SquaredNorm", LengthOf::SquaresSum),
    ("normL2Squared", LengthOf::SquaresSum),
    ("LinfNorm", LengthOf::Largest),
    ("normLinf", LengthOf::Largest),
];

/// What is measured and the list, when `expression` is one of them.
pub(crate) fn asked(expression: &Expression) -> Option<(LengthOf, &Expression)> {
    let Expression::Function(call) = expression else {
        return None;
    };
    let (_, of) = FUNCTIONS.iter().find(|(name, _)| is_plain(call, name))?;
    match call.args.as_slice() {
        [list] => Some((*of, list)),
        _ => None,
    }
}

/// It is infinity past the limits of floating point, and is read only for a list of 64-bit numbers.
pub(crate) fn list_length(
    of: LengthOf,
    (list, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    if kind != Kind::DoubleList {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::ListLength {
            of,
            past: PastFloat::InfinityOrZero,
            nulls: ListNulls::Never,
        },
        operands: vec![list],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}
