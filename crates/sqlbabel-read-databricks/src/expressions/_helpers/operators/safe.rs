//! The functions of Databricks that add, subtract or multiply, and give NULL for an answer too large.

use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_tree::operations::models::{Operator, PastType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::whole::{whole_arithmetic, whole_sides};
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// Each function, and what it does.
const FUNCTIONS: [(&str, Operator); 3] = [
    ("try_add", Operator::Add),
    ("try_subtract", Operator::Subtract),
    ("try_multiply", Operator::Multiply),
];

/// What `call` works out, when it is one of those functions.
pub(crate) fn safe_operator(call: &Function) -> Option<Operator> {
    FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .map(|(_, operator)| operator)
}

/// It between two whole numbers. On a stored table Databricks turns `try_add(1, a + 1)` into `a + 2` before it runs, so a failure inside a side becomes NULL. A side that is worked out is not read.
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
