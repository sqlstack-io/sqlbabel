//! The greatest common divisor and the lowest common multiple.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{CommonFails, CommonOf, Operation, PastType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::whole::whole_sides;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// The smallest type they take when both sides have it.
const FEWEST_BITS: u16 = 32;

/// Which of the two `expression` asks for, and its two sides.
pub(crate) fn asked(expression: &Expression) -> Option<(CommonOf, &Expression, &Expression)> {
    let (asked, arguments) = match expression {
        Expression::Function(call) if is_plain(call, "gcd") => {
            (CommonOf::Divisor, call.args.as_slice())
        }
        Expression::Function(call) if is_plain(call, "lcm") => {
            (CommonOf::Multiple, call.args.as_slice())
        }
        _ => return None,
    };
    match arguments {
        [left, right] => Some((asked, left, right)),
        _ => None,
    }
}

/// They answer in the wider side's type and fail past it. Two SMALLINT sides fail, and a decimal is not read.
pub(crate) fn gcd_lcm(
    of: CommonOf,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let (left_type, right_type) =
        whole_sides(left_kind, right_kind).ok_or(Unread::UnsupportedTypes)?;
    let result = if left_type.bits < right_type.bits {
        right_type
    } else {
        left_type
    };
    if result.bits < FEWEST_BITS {
        return Err(Unread::UnsupportedTypes);
    }
    let operation = Operation::Common {
        of,
        left: left_type,
        right: right_type,
        result,
        past: PastType::Error,
        fails: CommonFails::Never,
    };
    Ok((between(operation, left, right), Kind::Whole(result)))
}
