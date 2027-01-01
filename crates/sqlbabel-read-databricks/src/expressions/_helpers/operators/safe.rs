//! The functions of Databricks that add, subtract or multiply, and give NULL for an answer too large.

use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_tree::operations::models::{Operator, PastType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::operators::arithmetic::arithmetic;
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

/// It between two numbers, which is the operator but for an answer too large.
pub(crate) fn safe_arithmetic(
    operator: Operator,
    left: (Node, Kind),
    right: (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    arithmetic(operator, left, right, PastType::Null)
}
