//! The functions of BigQuery that add, subtract or multiply, and give NULL for an answer too large.

use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_tree::operations::models::{Operator, PastType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::whole::whole_negate;
use crate::expressions::_helpers::operators::arithmetic::{arithmetic, negate};
use crate::expressions::_helpers::operators::divide::is_numeric;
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

/// It between two numbers, which is the operator but for an answer too large.
pub(crate) fn safe_arithmetic(
    operator: Operator,
    left: (Node, Kind),
    right: (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    arithmetic(operator, left, right, PastType::Null)
}

/// `SAFE_NEGATE`. NUMERIC and FLOAT64 hold the other sign of every number, so there it is a minus sign. The lowest BIGNUMERIC gives NULL, which is not read.
pub(crate) fn safe_negate((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    match kind {
        Kind::Whole(whole) => Ok(whole_negate(value, whole, PastType::Null)),
        Kind::Decimal(decimal) if !is_numeric(decimal) => Err(Unread::Unsupported),
        _ => negate((value, kind)),
    }
}
