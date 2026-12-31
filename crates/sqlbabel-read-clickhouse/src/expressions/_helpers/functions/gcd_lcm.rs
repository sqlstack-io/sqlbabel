//! The greatest common divisor and the lowest common multiple.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::main::exact::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::models::{
    CommonFails, CommonOf, Operation, Operator, PastType, WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::whole::{grown, whole_sides};
use crate::expressions::_helpers::operators::whole_divide::node;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most bits of a side whose answers were measured.
const MOST_BITS: u16 = 128;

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

/// They answer in the next size up, to 64 bits, signed when either side is. Both sides are first put in that type, so where it does not hold them, as for a signed number beside a UInt64, the answer can be wrong and is not read. A multiple past 64 bits or more wraps round.
pub(crate) fn gcd_lcm(
    of: CommonOf,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let (left_type, right_type) =
        whole_sides(left_kind, right_kind).ok_or(Unread::UnsupportedTypes)?;
    let result = WholeType {
        bits: grown(left_type.bits.max(right_type.bits)),
        signed: left_type.signed || right_type.signed,
    };
    if result.bits > MOST_BITS
        || !holds_whole(result, left_type)
        || !holds_whole(result, right_type)
    {
        return Err(Unread::UnsupportedTypes);
    }
    let fits = of == CommonOf::Divisor
        || exact_whole(Operator::Multiply, left_type, right_type)
            .is_some_and(|exact| holds_whole(result, exact));
    let operation = Operation::Common {
        of,
        left: left_type,
        right: right_type,
        result,
        past: if fits {
            PastType::Error
        } else {
            PastType::Wraps
        },
        fails: CommonFails::ZeroAndLimits,
    };
    Ok((node(operation, left, right)?, Kind::Whole(result)))
}
