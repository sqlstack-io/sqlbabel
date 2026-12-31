//! The greatest common divisor and the lowest common multiple.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{CommonFails, CommonOf, Operation, PastType, WholeType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::whole::whole_sides;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The bits of a BIGINT.
const BIGINT_BITS: u16 = 64;
/// The bits of a HUGEINT.
const HUGEINT_BITS: u16 = 128;

/// Which of the two `expression` asks for, and its two sides.
pub(crate) fn asked(expression: &Expression) -> Option<(CommonOf, &Expression, &Expression)> {
    let (asked, arguments) = match expression {
        Expression::Function(call)
            if is_plain(call, "gcd") || is_plain(call, "greatest_common_divisor") =>
        {
            (CommonOf::Divisor, call.args.as_slice())
        }
        Expression::Function(call)
            if is_plain(call, "lcm") || is_plain(call, "least_common_multiple") =>
        {
            (CommonOf::Multiple, call.args.as_slice())
        }
        _ => return None,
    };
    match arguments {
        [left, right] => Some((asked, left, right)),
        _ => None,
    }
}

/// They answer in a BIGINT, or in a HUGEINT where a side does not fit one, and fail past it. They do not take a UHUGEINT.
pub(crate) fn gcd_lcm(
    of: CommonOf,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let (left_type, right_type) =
        whole_sides(left_kind, right_kind).ok_or(Unread::UnsupportedTypes)?;
    let needed = bits(left_type).max(bits(right_type));
    if needed > HUGEINT_BITS {
        return Err(Unread::UnsupportedTypes);
    }
    let result = WholeType {
        bits: if needed > BIGINT_BITS {
            HUGEINT_BITS
        } else {
            BIGINT_BITS
        },
        signed: true,
    };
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

/// How many bits a signed type needs to hold every value of `side`.
fn bits(side: WholeType) -> u16 {
    side.bits.saturating_add(u16::from(!side.signed))
}
