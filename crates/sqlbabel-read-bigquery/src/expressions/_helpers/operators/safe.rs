//! The functions of BigQuery that add, subtract or multiply, and give NULL for an answer too large.

use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_tree::operations::models::{Operator, PastType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::whole::{whole_arithmetic, whole_negate, whole_sides};
use crate::expressions::models::Kind;

/// Each function, and what it does.
const FUNCTIONS: [(&str, Operator); 3] = [
    ("SAFE_ADD", Operator::Add),
    ("SAFE_SUBTRACT", Operator::Subtract),
    ("SAFE_MULTIPLY", Operator::Multiply),
];

/// What `call` works out, when it is one of those functions.
pub(crate) fn safe_operator(call: &Function) -> Option<Operator> {
    FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .map(|(_, operator)| operator)
}

/// It between two whole numbers. A side that is worked out is not read: whether a failure inside it is always noticed was not measured on stored tables.
pub(crate) fn safe_arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    if [&left, &right]
        .into_iter()
        .any(|side| matches!(side, Node::Operation { .. }))
    {
        return Err(Unread::Unsupported);
    }
    let (left_type, right_type) =
        whole_sides(left_kind, right_kind).ok_or(Unread::UnsupportedTypes)?;
    Ok(whole_arithmetic(
        operator,
        (left, left_type),
        (right, right_type),
        PastType::Null,
    ))
}

/// `SAFE_NEGATE` of a whole-number column.
pub(crate) fn safe_negate((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    match (&value, kind) {
        (Node::Operation { .. }, _) => Err(Unread::Unsupported),
        (_, Kind::Whole(whole)) => Ok(whole_negate(value, whole, PastType::Null)),
        _ => Err(Unread::UnsupportedTypes),
    }
}
